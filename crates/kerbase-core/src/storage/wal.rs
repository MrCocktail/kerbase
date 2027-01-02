//! Journal de reprise (WAL) : voir `docs/adr/0002-journal-de-reprise-wal.md`.
//!
//! ```text
//! Fichier        : [magic (7 octets)][version (u8)] puis des enregistrements
//! Enregistrement : [payload_len (u32)][payload_crc (u32)][header_crc (u32)][payload]
//! Payload        : [op_count (u32)] puis op_count entrées
//! ```

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::codec::{read_entry, write_entry};
use super::crc32::crc32;
use super::files::{sync_parent_dir, temp_path_for};
use super::{KeyVersion, Value};

const FILE_HEADER: &[u8; 8] = b"KERBWAL\x01";
const RECORD_HEADER_LEN: usize = 12;

/// Journal actif, ouvert en écriture à la fin du fichier.
#[derive(Debug)]
pub(crate) struct Wal {
    path: PathBuf,
    file: File,
    len: u64,
}

impl Wal {
    /// Crée un journal vide et durable, en remplaçant un éventuel fichier existant.
    pub(crate) fn create(path: &Path) -> Result<Self, String> {
        Self::create_with(path, &[])
    }

    /// Relit un journal existant et retourne ses entrées dans l'ordre d'écriture.
    ///
    /// Une dernière écriture interrompue est retirée ; toute autre anomalie est une erreur.
    pub(crate) fn open(path: &Path) -> Result<(Self, Vec<(KeyVersion, Value)>), String> {
        let context = |error: String| format!("cannot open wal '{}': {error}", path.display());

        let bytes = fs::read(path).map_err(|error| context(error.to_string()))?;
        let (entries, valid_len) = replay(&bytes).map_err(context)?;

        // Le contenu relu peut n'exister que dans le cache du système : après un échec de
        // `fsync`, resynchroniser le même fichier ne garantirait rien. On le réécrit donc.
        let wal = Self::create_with(path, &bytes[FILE_HEADER.len()..valid_len])?;

        Ok((wal, entries))
    }

    /// Ajoute un enregistrement et attend qu'il soit sur le disque.
    ///
    /// Après une erreur, l'état du fichier est inconnu : il ne faut plus rien y écrire.
    pub(crate) fn append(&mut self, record: &[u8]) -> Result<(), String> {
        self.file
            .write_all(record)
            .and_then(|()| self.file.sync_data())
            .map_err(|error| format!("cannot write wal '{}': {error}", self.path.display()))?;
        self.len += record.len() as u64;
        Ok(())
    }

    /// Taille du fichier journal en octets.
    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    /// Chemin du fichier journal.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn create_with(path: &Path, records: &[u8]) -> Result<Self, String> {
        let create = || -> io::Result<File> {
            let temp_path = temp_path_for(path);
            let mut file = File::create(&temp_path)?;
            file.write_all(FILE_HEADER)?;
            file.write_all(records)?;
            file.sync_all()?;
            fs::rename(&temp_path, path)?;
            sync_parent_dir(path)?;
            Ok(file)
        };

        let file =
            create().map_err(|error| format!("cannot create wal '{}': {error}", path.display()))?;

        Ok(Self {
            path: path.to_path_buf(),
            file,
            len: (FILE_HEADER.len() + records.len()) as u64,
        })
    }

    /// Simule une panne du disque : les prochaines écritures échoueront.
    #[cfg(test)]
    pub(crate) fn break_writes(&mut self) {
        self.file = File::open(&self.path).expect("wal should exist");
    }
}

/// Encode un lot sous la forme d'un enregistrement prêt à être ajouté au journal.
pub(crate) fn encode_record(entries: &[(KeyVersion, Value)]) -> Result<Vec<u8>, String> {
    let op_count =
        u32::try_from(entries.len()).map_err(|_| "write batch has too many operations")?;

    let mut record = vec![0u8; RECORD_HEADER_LEN];
    record.extend_from_slice(&op_count.to_be_bytes());
    for (key_version, value) in entries {
        write_entry(&mut record, key_version, value).map_err(|error| error.to_string())?;
    }

    let payload = &record[RECORD_HEADER_LEN..];
    let payload_len = u32::try_from(payload.len()).map_err(|_| "write batch is too large")?;
    let payload_crc = crc32(payload);

    record[0..4].copy_from_slice(&payload_len.to_be_bytes());
    record[4..8].copy_from_slice(&payload_crc.to_be_bytes());
    let header_crc = crc32(&record[0..8]);
    record[8..12].copy_from_slice(&header_crc.to_be_bytes());

    Ok(record)
}

/// Décode un journal et retourne ses entrées avec la taille de sa partie valide.
///
/// Chaque écriture confirmée est synchronisée avant la suivante. Une écriture interrompue
/// est donc toujours la dernière : une anomalie suivie d'autres données est une corruption.
fn replay(bytes: &[u8]) -> Result<(Vec<(KeyVersion, Value)>, usize), String> {
    if !bytes.starts_with(FILE_HEADER) {
        return Err("invalid header or unsupported version".to_string());
    }

    let mut entries = Vec::new();
    let mut offset = FILE_HEADER.len();

    while offset < bytes.len() {
        let rest = &bytes[offset..];

        let Some(header) = RecordHeader::parse(rest) else {
            if contains_valid_record(&rest[1..]) {
                return Err(format!("corrupted record header at offset {offset}"));
            }
            break;
        };

        let Some(payload) = header.valid_payload(rest) else {
            if header.record_len() < rest.len() as u64 {
                return Err(format!("corrupted record at offset {offset}"));
            }
            break;
        };

        decode_payload(payload, &mut entries)
            .map_err(|error| format!("invalid record at offset {offset}: {error}"))?;
        offset += RECORD_HEADER_LEN + payload.len();
    }

    Ok((entries, offset))
}

struct RecordHeader {
    payload_len: u32,
    payload_crc: u32,
}

impl RecordHeader {
    /// Lit un en-tête, ou retourne `None` s'il est incomplet ou invalide.
    fn parse(bytes: &[u8]) -> Option<Self> {
        let header = bytes.first_chunk::<RECORD_HEADER_LEN>()?;
        let [l0, l1, l2, l3, p0, p1, p2, p3, h0, h1, h2, h3] = *header;

        (crc32(&header[0..8]) == u32::from_be_bytes([h0, h1, h2, h3])).then_some(Self {
            payload_len: u32::from_be_bytes([l0, l1, l2, l3]),
            payload_crc: u32::from_be_bytes([p0, p1, p2, p3]),
        })
    }

    fn record_len(&self) -> u64 {
        RECORD_HEADER_LEN as u64 + u64::from(self.payload_len)
    }

    /// Retourne le payload de l'enregistrement s'il est complet et intact.
    fn valid_payload<'a>(&self, record: &'a [u8]) -> Option<&'a [u8]> {
        let end = usize::try_from(self.record_len()).ok()?;
        let payload = record.get(RECORD_HEADER_LEN..end)?;
        (crc32(payload) == self.payload_crc).then_some(payload)
    }
}

fn contains_valid_record(bytes: &[u8]) -> bool {
    (0..bytes.len()).any(|start| {
        let candidate = &bytes[start..];
        RecordHeader::parse(candidate)
            .is_some_and(|header| header.valid_payload(candidate).is_some())
    })
}

fn decode_payload(
    mut payload: &[u8],
    entries: &mut Vec<(KeyVersion, Value)>,
) -> Result<(), String> {
    let (op_count, rest) = payload
        .split_first_chunk::<4>()
        .ok_or("missing operation count")?;
    let op_count = u32::from_be_bytes(*op_count);
    payload = rest;

    for _ in 0..op_count {
        let entry = read_entry(&mut payload)
            .map_err(|error| error.to_string())?
            .ok_or("missing operation")?;
        entries.push((entry.key_version, entry.value));
    }

    if !payload.is_empty() {
        return Err("unexpected data after the last operation".to_string());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &[u8], value: Value) -> (KeyVersion, Value) {
        let key_version = KeyVersion {
            user_key: key.to_vec(),
            timestamp: 7,
        };
        (key_version, value)
    }

    fn first_batch() -> Vec<(KeyVersion, Value)> {
        vec![
            entry(b"a", Value::Put(b"alpha".to_vec())),
            entry(b"b", Value::Tombstone),
        ]
    }

    fn second_batch() -> Vec<(KeyVersion, Value)> {
        vec![
            entry(b"c", Value::Put(b"gamma".to_vec())),
            entry(b"d", Value::Put(Vec::new())),
        ]
    }

    /// Journal de deux enregistrements, avec la position du second.
    fn sample() -> (Vec<u8>, usize) {
        let mut bytes = FILE_HEADER.to_vec();
        bytes.extend(encode_record(&first_batch()).expect("batch should encode"));
        let second = bytes.len();
        bytes.extend(encode_record(&second_batch()).expect("batch should encode"));
        (bytes, second)
    }

    #[test]
    fn replays_every_record_in_order() {
        let (bytes, _) = sample();
        let expected = [first_batch(), second_batch()].concat();
        assert_eq!(replay(&bytes), Ok((expected, bytes.len())));
    }

    #[test]
    fn drops_a_last_record_cut_at_any_byte() {
        let (bytes, second) = sample();
        for end in second..bytes.len() {
            assert_eq!(replay(&bytes[..end]), Ok((first_batch(), second)), "cut at {end}");
        }
    }

    #[test]
    fn drops_a_last_record_with_unwritten_bytes() {
        let (bytes, second) = sample();
        // Le système peut agrandir le fichier avant d'y écrire les données.
        for start in second..bytes.len() {
            let mut torn = bytes.clone();
            torn[start..].fill(0);
            if torn == bytes {
                continue;
            }
            assert_eq!(replay(&torn), Ok((first_batch(), second)), "zeros from {start}");
        }
        // Le début peut aussi manquer alors que la suite est écrite.
        let mut torn = bytes.clone();
        torn[second..second + RECORD_HEADER_LEN].fill(0);
        assert_eq!(replay(&torn), Ok((first_batch(), second)));
    }

    #[test]
    fn rejects_corruption_followed_by_a_valid_record() {
        let (bytes, second) = sample();
        for position in 0..second {
            let mut corrupted = bytes.clone();
            corrupted[position] ^= 0xFF;
            assert!(replay(&corrupted).is_err(), "byte {position}");
        }
    }

    #[test]
    fn rejects_an_undecodable_record_with_valid_checksums() {
        let mut record = encode_record(&first_batch()).expect("batch should encode");
        record[RECORD_HEADER_LEN + 3] = 1; // Annonce une opération au lieu de deux.
        let payload_crc = crc32(&record[RECORD_HEADER_LEN..]);
        record[4..8].copy_from_slice(&payload_crc.to_be_bytes());
        let header_crc = crc32(&record[0..8]);
        record[8..12].copy_from_slice(&header_crc.to_be_bytes());

        let bytes = [FILE_HEADER.as_slice(), &record].concat();
        assert!(replay(&bytes).is_err());
    }
}
