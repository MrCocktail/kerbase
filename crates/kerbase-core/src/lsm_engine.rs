use std::fs;
use std::path::{Path, PathBuf};

use crate::storage::{MemTable, SSTable, Value};

/// Moteur LSM minimal orchestrant les écritures mémoire et les SSTables.
#[derive(Debug)]
pub struct LsmEngine {
    data_dir: PathBuf,
    memtable: MemTable,
    sstables: Vec<SSTable>,
    next_sstable_id: u64,
}

impl LsmEngine {
    /// Ouvre ou crée un répertoire de base de données Kerbase.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let data_dir = path.as_ref().to_path_buf();
        fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;

        let mut discovered_tables = Vec::new();
        let mut next_sstable_id = 0u64;

        for entry in fs::read_dir(&data_dir).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();

            if path.extension().and_then(|extension| extension.to_str()) != Some("sst") {
                continue;
            }

            let id = parse_sstable_id(&path)?;
            next_sstable_id = next_sstable_id.max(id + 1);
            discovered_tables.push((id, SSTable::open(&path)?));
        }

        discovered_tables.sort_by_key(|(id, _)| *id);
        let sstables = discovered_tables.into_iter().map(|(_, table)| table).collect();

        Ok(Self {
            data_dir,
            memtable: MemTable::new(),
            sstables,
            next_sstable_id,
        })
    }

    /// Insère ou met à jour une valeur associée à une clé à un instant T.
    pub fn put(&mut self, key: &[u8], value: &[u8], timestamp: u64) -> Result<(), String> {
        self.memtable.put(key, value, timestamp);
        Ok(())
    }

    /// Marque une clé comme supprimée à un instant T.
    pub fn delete(&mut self, key: &[u8], timestamp: u64) -> Result<(), String> {
        self.memtable.delete(key, timestamp);
        Ok(())
    }

    /// Récupère la valeur d'une clé telle qu'elle existait à un instant T.
    pub fn get(&self, key: &[u8], target_timestamp: u64) -> Result<Option<Vec<u8>>, String> {
        let mut best_match: Option<(u64, Value)> = None;

        for table in &self.sstables {
            if let Some((timestamp, value)) = table.latest_visible(key, target_timestamp)? {
                let should_replace = match &best_match {
                    Some((best_timestamp, _)) => timestamp >= *best_timestamp,
                    None => true,
                };

                if should_replace {
                    best_match = Some((timestamp, value));
                }
            }
        }

        if let Some((timestamp, value)) = self.memtable.latest_visible(key, target_timestamp) {
            let should_replace = match &best_match {
                Some((best_timestamp, _)) => timestamp >= *best_timestamp,
                None => true,
            };

            if should_replace {
                best_match = Some((timestamp, value.clone()));
            }
        }

        match best_match {
            Some((_, Value::Put(bytes))) => Ok(Some(bytes)),
            Some((_, Value::Tombstone)) | None => Ok(None),
        }
    }

    /// Force le flush de la MemTable courante sur le disque sous forme de SSTable.
    pub fn force_flush(&mut self) -> Result<(), String> {
        if self.memtable.is_empty() {
            return Ok(());
        }

        let entries = self.memtable.snapshot();
        let path = self
            .data_dir
            .join(format!("sstable-{:020}.sst", self.next_sstable_id));
        let table = SSTable::create(&path, &entries)?;

        self.sstables.push(table);
        self.next_sstable_id = self
            .next_sstable_id
            .checked_add(1)
            .ok_or_else(|| "sstable id overflow".to_string())?;
        self.memtable = MemTable::new();

        Ok(())
    }
}

fn parse_sstable_id(path: &Path) -> Result<u64, String> {
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "invalid sstable filename".to_string())?;

    let prefix = "sstable-";
    let suffix = ".sst";

    let id_str = file_name
        .strip_prefix(prefix)
        .and_then(|value| value.strip_suffix(suffix))
        .ok_or_else(|| format!("invalid sstable filename: {file_name}"))?;

    id_str
        .parse::<u64>()
        .map_err(|error| format!("invalid sstable id '{id_str}': {error}"))
}

#[cfg(test)]
mod tests {
    use super::LsmEngine;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(name: &str) -> PathBuf {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("kerbase-lsm-test-{name}-{timestamp}"))
    }

    #[test]
    fn supports_time_travel_across_memtable_and_sstable() -> Result<(), String> {
        let temp_dir = unique_temp_dir("time-travel");
        let mut engine = LsmEngine::open(&temp_dir)?;

        engine.put(b"user:1", b"v1", 10)?;
        engine.put(b"user:1", b"v2", 20)?;
        engine.put(b"user:2", b"alpha", 15)?;
        engine.force_flush()?;

        engine.put(b"user:1", b"v3", 30)?;
        engine.delete(b"user:2", 40)?;

        assert_eq!(engine.get(b"user:1", 5)?, None);
        assert_eq!(engine.get(b"user:1", 10)?, Some(b"v1".to_vec()));
        assert_eq!(engine.get(b"user:1", 25)?, Some(b"v2".to_vec()));
        assert_eq!(engine.get(b"user:1", 35)?, Some(b"v3".to_vec()));

        assert_eq!(engine.get(b"user:2", 14)?, None);
        assert_eq!(engine.get(b"user:2", 15)?, Some(b"alpha".to_vec()));
        assert_eq!(engine.get(b"user:2", 39)?, Some(b"alpha".to_vec()));
        assert_eq!(engine.get(b"user:2", 40)?, None);

        engine.force_flush()?;

        let reopened = LsmEngine::open(&temp_dir)?;
        assert_eq!(reopened.get(b"user:1", 25)?, Some(b"v2".to_vec()));
        assert_eq!(reopened.get(b"user:1", 35)?, Some(b"v3".to_vec()));
        assert_eq!(reopened.get(b"user:2", 40)?, None);

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())?;

        Ok(())
    }

    #[test]
    fn reads_before_first_version_of_last_key_after_flush() -> Result<(), String> {
        let temp_dir = unique_temp_dir("last-key");
        let mut engine = LsmEngine::open(&temp_dir)?;

        engine.put(b"users:1", b"alice", 1000)?;
        engine.put(b"users:2", b"bob", 1000)?;
        engine.force_flush()?;

        assert_eq!(engine.get(b"users:2", 500)?, None);
        assert_eq!(engine.get(b"users:2", 1000)?, Some(b"bob".to_vec()));

        let reopened = LsmEngine::open(&temp_dir)?;
        assert_eq!(reopened.get(b"users:2", 500)?, None);

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn interrupted_flush_does_not_prevent_reopening() -> Result<(), String> {
        let temp_dir = unique_temp_dir("interrupted-flush");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"k", b"v1", 1)?;
        engine.force_flush()?;

        // Simule un crash au milieu de l'écriture de la SSTable suivante.
        let partial = temp_dir.join("sstable-00000000000000000001.sst.tmp");
        fs::write(&partial, b"abc").map_err(|error| error.to_string())?;

        let mut reopened = LsmEngine::open(&temp_dir)?;
        assert_eq!(reopened.get(b"k", 1)?, Some(b"v1".to_vec()));

        reopened.put(b"k", b"v2", 2)?;
        reopened.force_flush()?;
        assert!(!partial.exists());
        assert_eq!(
            LsmEngine::open(&temp_dir)?.get(b"k", 2)?,
            Some(b"v2".to_vec())
        );

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn corrupted_sstable_error_names_the_file() -> Result<(), String> {
        let temp_dir = unique_temp_dir("corrupted");
        fs::create_dir_all(&temp_dir).map_err(|error| error.to_string())?;
        let name = "sstable-00000000000000000000.sst";
        fs::write(temp_dir.join(name), b"abc").map_err(|error| error.to_string())?;

        let error = LsmEngine::open(&temp_dir).expect_err("corrupted sstable must be reported");
        assert!(error.contains(name));

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }
}
