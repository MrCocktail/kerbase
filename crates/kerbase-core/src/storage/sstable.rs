use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::codec::{read_entry, write_entry};
use super::files::{sync_parent_dir, temp_path_for};
use super::{KeyVersion, Value};

#[derive(Debug, Clone)]
struct IndexEntry {
    user_key: Vec<u8>,
    offset: u64,
}

/// SSTable immuable associée à un fichier de données Kerbase.
#[derive(Debug, Clone)]
pub struct SSTable {
    path: PathBuf,
    index: Vec<IndexEntry>,
    /// Position de fin du bloc de données, où commence l'index.
    data_end: u64,
}

impl SSTable {
    /// Charge une SSTable existante depuis le disque.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let (index, data_end) = read_index(&path)
            .map_err(|error| format!("cannot open sstable '{}': {error}", path.display()))?;

        Ok(Self {
            path,
            index,
            data_end,
        })
    }

    /// Écrit une SSTable à partir d'un instantané de MemTable trié.
    ///
    /// Les données sont écrites et synchronisées dans un fichier temporaire, puis
    /// renommées : un crash pendant l'écriture ne laisse jamais de SSTable tronquée.
    pub fn create<P: AsRef<Path>>(path: P, entries: &[(KeyVersion, Value)]) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }

        let temp_path = temp_path_for(&path);
        let file = File::create(&temp_path).map_err(|error| error.to_string())?;
        let mut writer = BufWriter::new(file);
        let mut index = Vec::new();
        let mut current_offset: u64 = 0;
        let mut previous_key: Option<Vec<u8>> = None;

        for (key_version, value) in entries {
            if previous_key
                .as_ref()
                .map(|key| key != &key_version.user_key)
                .unwrap_or(true)
            {
                index.push(IndexEntry {
                    user_key: key_version.user_key.clone(),
                    offset: current_offset,
                });
                previous_key = Some(key_version.user_key.clone());
            }

            let written = write_entry(&mut writer, key_version, value).map_err(|error| error.to_string())?;
            current_offset = current_offset
                .checked_add(written)
                .ok_or_else(|| "sstable offset overflow".to_string())?;
        }

        let footer_bytes = encode_index(&index)?;
        writer.write_all(&footer_bytes).map_err(|error| error.to_string())?;
        writer
            .write_all(&(footer_bytes.len() as u64).to_be_bytes())
            .map_err(|error| error.to_string())?;
        let file = writer.into_inner().map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);

        fs::rename(&temp_path, &path).map_err(|error| error.to_string())?;
        sync_parent_dir(&path).map_err(|error| error.to_string())?;

        Ok(Self {
            path,
            index,
            data_end: current_offset,
        })
    }

    /// Récupère la version la plus récente d'une clé présente dans cette SSTable.
    pub(crate) fn latest_visible(
        &self,
        user_key: &[u8],
        target_timestamp: u64,
    ) -> Result<Option<(u64, Value)>, String> {
        let Some(index_entry) = self.find_index_entry(user_key) else {
            return Ok(None);
        };

        let mut file = File::open(&self.path).map_err(|error| error.to_string())?;
        file.seek(SeekFrom::Start(index_entry.offset))
            .map_err(|error| error.to_string())?;

        // Borne la lecture au bloc de données pour ne jamais décoder l'index comme une entrée.
        let mut data = file.take(self.data_end.saturating_sub(index_entry.offset));

        loop {
            let record = match read_entry(&mut data) {
                Ok(Some(record)) => record,
                Ok(None) => break,
                Err(error) => return Err(error.to_string()),
            };

            if record.key_version.user_key != user_key {
                break;
            }

            if record.key_version.timestamp <= target_timestamp {
                return Ok(Some((record.key_version.timestamp, record.value)));
            }
        }

        Ok(None)
    }

    fn find_index_entry(&self, user_key: &[u8]) -> Option<&IndexEntry> {
        self.index
            .binary_search_by(|entry| entry.user_key.as_slice().cmp(user_key))
            .ok()
            .map(|position| &self.index[position])
    }
}

fn encode_index(index: &[IndexEntry]) -> Result<Vec<u8>, String> {
    let mut buffer = Vec::new();
    buffer.extend_from_slice(&(index.len() as u32).to_be_bytes());

    for entry in index {
        buffer.extend_from_slice(&(entry.user_key.len() as u32).to_be_bytes());
        buffer.extend_from_slice(&entry.user_key);
        buffer.extend_from_slice(&entry.offset.to_be_bytes());
    }

    Ok(buffer)
}

/// Lit l'index et retourne aussi la position de fin du bloc de données.
fn read_index(path: &Path) -> Result<(Vec<IndexEntry>, u64), String> {
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    let file_len = metadata.len();
    if file_len < 8 {
        return Err("sstable file is too small".to_string());
    }

    let mut file = File::open(path).map_err(|error| error.to_string())?;
    file.seek(SeekFrom::Start(file_len - 8))
        .map_err(|error| error.to_string())?;

    let mut footer_len_bytes = [0u8; 8];
    file.read_exact(&mut footer_len_bytes)
        .map_err(|error| error.to_string())?;
    let footer_len = u64::from_be_bytes(footer_len_bytes);

    if footer_len > file_len - 8 {
        return Err("invalid sstable footer length".to_string());
    }

    let footer_start = file_len - 8 - footer_len;
    file.seek(SeekFrom::Start(footer_start))
        .map_err(|error| error.to_string())?;

    let mut footer_bytes = vec![0u8; footer_len as usize];
    file.read_exact(&mut footer_bytes)
        .map_err(|error| error.to_string())?;

    Ok((parse_index(&footer_bytes)?, footer_start))
}

fn parse_index(bytes: &[u8]) -> Result<Vec<IndexEntry>, String> {
    let mut cursor = Cursor::new(bytes);
    let mut count_bytes = [0u8; 4];
    cursor
        .read_exact(&mut count_bytes)
        .map_err(|error| error.to_string())?;
    let count = u32::from_be_bytes(count_bytes) as usize;

    let mut index = Vec::with_capacity(count);
    for _ in 0..count {
        let mut key_len_bytes = [0u8; 4];
        cursor
            .read_exact(&mut key_len_bytes)
            .map_err(|error| error.to_string())?;
        let key_len = u32::from_be_bytes(key_len_bytes) as usize;

        let mut user_key = vec![0u8; key_len];
        cursor
            .read_exact(&mut user_key)
            .map_err(|error| error.to_string())?;

        let mut offset_bytes = [0u8; 8];
        cursor
            .read_exact(&mut offset_bytes)
            .map_err(|error| error.to_string())?;

        index.push(IndexEntry {
            user_key,
            offset: u64::from_be_bytes(offset_bytes),
        });
    }

    Ok(index)
}