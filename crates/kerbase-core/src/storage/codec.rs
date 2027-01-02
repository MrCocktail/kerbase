//! Encodage binaire des entrées, commun aux SSTables et au journal.
//!
//! `[key_len (u32)][key][timestamp (u64)][value_type (u8)][value_len (u32)][value]`,
//! entiers en big-endian.

use std::io::{self, Read, Write};

use super::{KeyVersion, Value};

const VALUE_TYPE_PUT: u8 = 0;
const VALUE_TYPE_TOMBSTONE: u8 = 1;

/// Entrée décodée depuis un fichier.
pub(crate) struct EntryRecord {
    pub(crate) key_version: KeyVersion,
    pub(crate) value: Value,
}

/// Écrit une entrée et retourne le nombre d'octets écrits.
pub(crate) fn write_entry(
    writer: &mut impl Write,
    key_version: &KeyVersion,
    value: &Value,
) -> io::Result<u64> {
    let mut written: u64 = 0;

    let key_len = encode_len(key_version.user_key.len(), "key")?;
    writer.write_all(&key_len.to_be_bytes())?;
    written += 4;

    writer.write_all(&key_version.user_key)?;
    written += key_version.user_key.len() as u64;

    writer.write_all(&key_version.timestamp.to_be_bytes())?;
    written += 8;

    match value {
        Value::Put(bytes) => {
            writer.write_all(&[VALUE_TYPE_PUT])?;
            written += 1;

            let value_len = encode_len(bytes.len(), "value")?;
            writer.write_all(&value_len.to_be_bytes())?;
            written += 4;

            writer.write_all(bytes)?;
            written += bytes.len() as u64;
        }
        Value::Tombstone => {
            writer.write_all(&[VALUE_TYPE_TOMBSTONE])?;
            written += 1;

            writer.write_all(&0u32.to_be_bytes())?;
            written += 4;
        }
    }

    Ok(written)
}

/// Lit l'entrée suivante, ou `None` à la fin des données.
pub(crate) fn read_entry(reader: &mut impl Read) -> io::Result<Option<EntryRecord>> {
    let mut key_len_bytes = [0u8; 4];
    match reader.read_exact(&mut key_len_bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }

    let key_len = u32::from_be_bytes(key_len_bytes) as usize;
    let mut user_key = vec![0u8; key_len];
    reader.read_exact(&mut user_key)?;

    let mut timestamp_bytes = [0u8; 8];
    reader.read_exact(&mut timestamp_bytes)?;
    let timestamp = u64::from_be_bytes(timestamp_bytes);

    let mut value_type = [0u8; 1];
    reader.read_exact(&mut value_type)?;

    let mut value_len_bytes = [0u8; 4];
    reader.read_exact(&mut value_len_bytes)?;
    let value_len = u32::from_be_bytes(value_len_bytes) as usize;

    let value = match value_type[0] {
        VALUE_TYPE_PUT => {
            let mut bytes = vec![0u8; value_len];
            reader.read_exact(&mut bytes)?;
            Value::Put(bytes)
        }
        VALUE_TYPE_TOMBSTONE => {
            if value_len > 0 {
                let mut discard = vec![0u8; value_len];
                reader.read_exact(&mut discard)?;
            }
            Value::Tombstone
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid entry value type",
            ));
        }
    };

    Ok(Some(EntryRecord {
        key_version: KeyVersion {
            user_key,
            timestamp,
        },
        value,
    }))
}

/// Convertit une taille en `u32` au lieu de la tronquer silencieusement.
fn encode_len(len: usize, what: &str) -> io::Result<u32> {
    u32::try_from(len).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{what} is too large: {len} bytes"),
        )
    })
}
