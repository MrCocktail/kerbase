use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

use crate::storage::files::sync_parent_dir;
use crate::storage::wal::{self, Wal};
use crate::storage::{MemTable, SSTable, Value, WriteBatch};

const LOCK_FILE: &str = "LOCK";

/// Réglages d'un moteur, à passer à [`LsmEngine::open_with_options`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineOptions {
    /// Taille du journal, en octets, à partir de laquelle la MemTable est flushée
    /// automatiquement. Vaut 64 Mio par défaut.
    pub flush_threshold_bytes: u64,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            flush_threshold_bytes: 64 * 1024 * 1024,
        }
    }
}

/// Moteur LSM minimal orchestrant le journal, les écritures mémoire et les SSTables.
///
/// Une base ne peut être ouverte que par un seul moteur à la fois.
#[derive(Debug)]
pub struct LsmEngine {
    data_dir: PathBuf,
    options: EngineOptions,
    memtable: MemTable,
    /// Journal de la MemTable courante, de numéro `next_sstable_id`.
    wal: Wal,
    sstables: Vec<SSTable>,
    next_sstable_id: u64,
    /// Cause de l'arrêt des écritures, après un échec du journal ou d'un flush.
    write_failure: Option<String>,
    /// Le verrou est libéré à la fermeture de ce fichier.
    _lock: File,
}

impl LsmEngine {
    /// Ouvre ou crée un répertoire de base de données Kerbase, avec les réglages par défaut.
    ///
    /// Les écritures confirmées mais pas encore flushées sont relues depuis le journal.
    /// L'ouverture échoue si la base est déjà ouverte ou si un fichier est corrompu.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        Self::open_with_options(path, EngineOptions::default())
    }

    /// Comme [`LsmEngine::open`], avec des réglages choisis par l'appelant.
    pub fn open_with_options<P: AsRef<Path>>(
        path: P,
        options: EngineOptions,
    ) -> Result<Self, String> {
        let data_dir = path.as_ref().to_path_buf();
        create_data_dir(&data_dir)?;
        let lock = lock_data_dir(&data_dir)?;

        let mut discovered_tables = Vec::new();
        let mut wal_files = Vec::new();
        let mut next_sstable_id = 0u64;

        for entry in fs::read_dir(&data_dir).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();

            match path.extension().and_then(|extension| extension.to_str()) {
                Some("sst") => {
                    let id = parse_file_id(&path, "sstable-", ".sst")?;
                    next_sstable_id = next_sstable_id.max(following_id(id)?);
                    discovered_tables.push((id, SSTable::open(&path)?));
                }
                Some("log") => wal_files.push((parse_file_id(&path, "wal-", ".log")?, path)),
                _ => {}
            }
        }

        discovered_tables.sort_by_key(|(id, _)| *id);
        let sstables = discovered_tables.into_iter().map(|(_, table)| table).collect();

        if let Some((id, path)) = wal_files.iter().find(|(id, _)| *id > next_sstable_id) {
            return Err(format!(
                "wal '{}' found but sstable {} is missing",
                path.display(),
                id - 1
            ));
        }

        let wal_path = wal_path(&data_dir, next_sstable_id);
        // Rend durables les SSTables trouvées avant de supprimer les journaux qu'elles remplacent.
        sync_parent_dir(&wal_path).map_err(|error| error.to_string())?;
        for (_, path) in wal_files.iter().filter(|(id, _)| *id < next_sstable_id) {
            fs::remove_file(path)
                .map_err(|error| format!("cannot remove wal '{}': {error}", path.display()))?;
        }

        let mut memtable = MemTable::new();
        let wal = if wal_files.iter().any(|(id, _)| *id == next_sstable_id) {
            let (wal, entries) = Wal::open(&wal_path)?;
            for (key_version, value) in entries {
                memtable.insert(key_version.user_key, key_version.timestamp, value);
            }
            wal
        } else {
            Wal::create(&wal_path)?
        };

        Ok(Self {
            data_dir,
            options,
            memtable,
            wal,
            sstables,
            next_sstable_id,
            write_failure: None,
            _lock: lock,
        })
    }

    /// Insère ou met à jour une valeur associée à une clé à un instant T.
    ///
    /// Mêmes garanties que [`LsmEngine::write`].
    pub fn put(&mut self, key: &[u8], value: &[u8], timestamp: u64) -> Result<(), String> {
        let mut batch = WriteBatch::new();
        batch.put(key, value, timestamp);
        self.write(batch)
    }

    /// Marque une clé comme supprimée à un instant T.
    ///
    /// Mêmes garanties que [`LsmEngine::write`].
    pub fn delete(&mut self, key: &[u8], timestamp: u64) -> Result<(), String> {
        let mut batch = WriteBatch::new();
        batch.delete(key, timestamp);
        self.write(batch)
    }

    /// Applique un lot d'écritures en entier ou pas du tout, avec une seule synchronisation.
    ///
    /// Au retour de `Ok`, le lot est sur le disque et survit à un crash. Si l'écriture du
    /// journal échoue, le lot n'est pas visible et le moteur refuse toute écriture jusqu'à sa
    /// réouverture. Le lot peut alors réapparaître s'il avait quand même atteint le disque.
    ///
    /// Si le journal a atteint le seuil de flush, la MemTable est d'abord flushée. Si ce flush
    /// échoue, le lot est refusé sans avoir été appliqué.
    pub fn write(&mut self, batch: WriteBatch) -> Result<(), String> {
        self.ensure_writable()?;
        if batch.is_empty() {
            return Ok(());
        }

        let record = wal::encode_record(batch.entries())?;
        if self.wal.len() >= self.options.flush_threshold_bytes {
            self.force_flush()?;
        }

        let appended = self.wal.append(&record);
        self.stop_writes_on_error(appended)?;

        for (key_version, value) in batch.into_entries() {
            self.memtable
                .insert(key_version.user_key, key_version.timestamp, value);
        }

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
    ///
    /// Après un échec, le moteur refuse toute écriture jusqu'à sa réouverture.
    pub fn force_flush(&mut self) -> Result<(), String> {
        self.ensure_writable()?;
        if self.memtable.is_empty() {
            return Ok(());
        }

        // Si la SSTable existe alors que le flush a échoué, le journal courant sera jugé
        // périmé à la réouverture : plus rien ne doit y être écrit.
        let flushed = self.flush_memtable();
        self.stop_writes_on_error(flushed)
    }

    fn flush_memtable(&mut self) -> Result<(), String> {
        let next_id = following_id(self.next_sstable_id)?;
        let entries = self.memtable.snapshot();
        let path = self
            .data_dir
            .join(format!("sstable-{:020}.sst", self.next_sstable_id));

        let table = SSTable::create(&path, &entries)?;
        let new_wal = Wal::create(&wal_path(&self.data_dir, next_id))?;

        let old_wal = std::mem::replace(&mut self.wal, new_wal);
        self.sstables.push(table);
        self.next_sstable_id = next_id;
        self.memtable = MemTable::new();

        // Un échec est sans gravité : la prochaine ouverture supprimera ce journal périmé.
        let _ = fs::remove_file(old_wal.path());

        Ok(())
    }

    fn ensure_writable(&self) -> Result<(), String> {
        match &self.write_failure {
            Some(cause) => Err(format!(
                "writes are disabled until the database is reopened: {cause}"
            )),
            None => Ok(()),
        }
    }

    fn stop_writes_on_error(&mut self, result: Result<(), String>) -> Result<(), String> {
        if let Err(error) = &result {
            self.write_failure = Some(error.clone());
        }
        result
    }
}

/// Crée le répertoire de données et rend durables les répertoires ajoutés.
fn create_data_dir(data_dir: &Path) -> Result<(), String> {
    let missing: Vec<&Path> = data_dir
        .ancestors()
        .take_while(|path| !path.as_os_str().is_empty() && !path.exists())
        .collect();

    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    for path in missing {
        sync_parent_dir(path).map_err(|error| error.to_string())?;
    }

    Ok(())
}

fn lock_data_dir(data_dir: &Path) -> Result<File, String> {
    let context =
        |error: std::io::Error| format!("cannot lock database '{}': {error}", data_dir.display());

    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join(LOCK_FILE))
        .map_err(context)?;

    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            Err(format!("database '{}' is already open", data_dir.display()))
        }
        Err(TryLockError::Error(error)) => Err(context(error)),
    }
}

fn wal_path(data_dir: &Path, id: u64) -> PathBuf {
    data_dir.join(format!("wal-{id:020}.log"))
}

fn following_id(id: u64) -> Result<u64, String> {
    id.checked_add(1)
        .ok_or_else(|| "sstable id overflow".to_string())
}

fn parse_file_id(path: &Path, prefix: &str, suffix: &str) -> Result<u64, String> {
    let invalid = || format!("invalid database file name '{}'", path.display());

    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(prefix))
        .and_then(|name| name.strip_suffix(suffix))
        .ok_or_else(invalid)?
        .parse::<u64>()
        .map_err(|_| invalid())
}

#[cfg(test)]
mod tests {
    use super::{EngineOptions, LsmEngine, WriteBatch, wal_path};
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

        drop(engine);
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

        drop(engine);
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

        drop(engine);
        let mut reopened = LsmEngine::open(&temp_dir)?;
        assert_eq!(reopened.get(b"k", 1)?, Some(b"v1".to_vec()));

        reopened.put(b"k", b"v2", 2)?;
        reopened.force_flush()?;
        assert!(!partial.exists());
        drop(reopened);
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

    #[test]
    fn confirmed_writes_survive_reopening_without_flush() -> Result<(), String> {
        let temp_dir = unique_temp_dir("wal-replay");
        // Sans migration : la base contient déjà une SSTable mais aucun journal.
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"a", b"v1", 10)?;
        engine.put(b"b", b"v1", 10)?;
        engine.force_flush()?;
        drop(engine);
        fs::remove_file(wal_path(&temp_dir, 1)).map_err(|error| error.to_string())?;

        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"a", b"v2", 20)?;
        engine.delete(b"b", 20)?;
        drop(engine);

        for _ in 0..2 {
            let engine = LsmEngine::open(&temp_dir)?;
            assert_eq!(engine.get(b"a", 15)?, Some(b"v1".to_vec()));
            assert_eq!(engine.get(b"a", 20)?, Some(b"v2".to_vec()));
            assert_eq!(engine.get(b"b", 15)?, Some(b"v1".to_vec()));
            assert_eq!(engine.get(b"b", 20)?, None);
        }

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn interrupted_batch_is_dropped_entirely_and_writing_resumes() -> Result<(), String> {
        let temp_dir = unique_temp_dir("wal-torn-batch");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"kept", b"v", 1)?;
        let mut batch = WriteBatch::new();
        batch.put(b"x", b"v", 2);
        batch.put(b"y", b"v", 2);
        engine.write(batch)?;
        drop(engine);

        let path = wal_path(&temp_dir, 0);
        let bytes = fs::read(&path).map_err(|error| error.to_string())?;
        fs::write(&path, &bytes[..bytes.len() - 1]).map_err(|error| error.to_string())?;

        let mut engine = LsmEngine::open(&temp_dir)?;
        assert_eq!(engine.get(b"x", 2)?, None);
        assert_eq!(engine.get(b"y", 2)?, None);
        engine.put(b"z", b"v", 3)?;
        drop(engine);

        let engine = LsmEngine::open(&temp_dir)?;
        assert_eq!(engine.get(b"kept", 3)?, Some(b"v".to_vec()));
        assert_eq!(engine.get(b"x", 3)?, None);
        assert_eq!(engine.get(b"z", 3)?, Some(b"v".to_vec()));

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn corrupted_wal_error_names_the_file() -> Result<(), String> {
        let temp_dir = unique_temp_dir("wal-corrupted");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"a", b"v", 1)?;
        engine.put(b"b", b"v", 1)?;
        drop(engine);

        let path = wal_path(&temp_dir, 0);
        let mut bytes = fs::read(&path).map_err(|error| error.to_string())?;
        bytes[25] ^= 0xFF;
        fs::write(&path, &bytes).map_err(|error| error.to_string())?;

        let error = LsmEngine::open(&temp_dir).expect_err("corrupted wal must be reported");
        assert!(error.contains("wal-00000000000000000000.log"));
        // Le refus laisse le journal intact.
        assert_eq!(fs::read(&path).map_err(|error| error.to_string())?, bytes);

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn crash_at_any_step_of_a_flush_keeps_the_data() -> Result<(), String> {
        // Étapes : SSTable créée, journal suivant créé, puis ancien journal supprimé.
        for (new_wal_exists, old_wal_exists) in [(false, true), (true, true), (true, false)] {
            let temp_dir = unique_temp_dir("wal-flush-crash");
            let mut engine = LsmEngine::open(&temp_dir)?;
            engine.put(b"k", b"old", 1)?;
            let old_wal = fs::read(wal_path(&temp_dir, 0)).map_err(|error| error.to_string())?;
            engine.force_flush()?;
            assert!(!wal_path(&temp_dir, 0).exists());

            if new_wal_exists {
                engine.put(b"k2", b"v", 1)?;
            }
            drop(engine);
            if !new_wal_exists {
                fs::remove_file(wal_path(&temp_dir, 1)).map_err(|error| error.to_string())?;
            }
            if old_wal_exists {
                fs::write(wal_path(&temp_dir, 0), &old_wal).map_err(|error| error.to_string())?;
            }

            let engine = LsmEngine::open(&temp_dir)?;
            assert!(!wal_path(&temp_dir, 0).exists());
            assert_eq!(engine.get(b"k", 1)?, Some(b"old".to_vec()));
            assert_eq!(engine.get(b"k2", 1)?.is_some(), new_wal_exists);

            fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())?;
        }

        Ok(())
    }

    #[test]
    fn obsolete_wal_never_hides_a_newer_value() -> Result<(), String> {
        let temp_dir = unique_temp_dir("wal-obsolete");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"k", b"old", 1)?;
        let old_wal = fs::read(wal_path(&temp_dir, 0)).map_err(|error| error.to_string())?;
        engine.force_flush()?;
        engine.put(b"k", b"new", 1)?;
        engine.force_flush()?;
        drop(engine);
        fs::write(wal_path(&temp_dir, 0), &old_wal).map_err(|error| error.to_string())?;

        let engine = LsmEngine::open(&temp_dir)?;
        assert_eq!(engine.get(b"k", 1)?, Some(b"new".to_vec()));

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn missing_sstable_is_reported() -> Result<(), String> {
        let temp_dir = unique_temp_dir("wal-missing-sstable");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"k", b"v", 1)?;
        engine.force_flush()?;
        drop(engine);
        fs::remove_file(temp_dir.join("sstable-00000000000000000000.sst"))
            .map_err(|error| error.to_string())?;

        assert!(LsmEngine::open(&temp_dir).is_err());

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn failed_wal_write_stops_writes_until_reopening() -> Result<(), String> {
        let temp_dir = unique_temp_dir("wal-failure");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"a", b"v", 1)?;

        engine.wal.break_writes();
        assert!(engine.put(b"b", b"v", 1).is_err());
        assert_eq!(engine.get(b"a", 1)?, Some(b"v".to_vec()));
        assert_eq!(engine.get(b"b", 1)?, None);
        assert!(engine.put(b"c", b"v", 1).is_err());
        assert!(engine.force_flush().is_err());
        drop(engine);

        let mut engine = LsmEngine::open(&temp_dir)?;
        assert_eq!(engine.get(b"a", 1)?, Some(b"v".to_vec()));
        engine.put(b"c", b"v", 1)?;

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn failed_flush_stops_writes_without_losing_data() -> Result<(), String> {
        let temp_dir = unique_temp_dir("flush-failure");
        let mut engine = LsmEngine::open(&temp_dir)?;
        engine.put(b"a", b"v", 1)?;

        // Un répertoire à la place du journal suivant fait échouer le flush après la SSTable.
        let blocker = wal_path(&temp_dir, 1);
        fs::create_dir(&blocker).map_err(|error| error.to_string())?;
        assert!(engine.force_flush().is_err());
        assert!(engine.put(b"b", b"v", 1).is_err());
        assert_eq!(engine.get(b"a", 1)?, Some(b"v".to_vec()));
        drop(engine);
        fs::remove_dir(&blocker).map_err(|error| error.to_string())?;

        let mut engine = LsmEngine::open(&temp_dir)?;
        assert_eq!(engine.get(b"a", 1)?, Some(b"v".to_vec()));
        engine.put(b"b", b"v", 1)?;

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn flushes_automatically_once_the_threshold_is_reached() -> Result<(), String> {
        let temp_dir = unique_temp_dir("auto-flush");
        let options = EngineOptions {
            flush_threshold_bytes: 200,
        };
        let mut engine = LsmEngine::open_with_options(&temp_dir, options.clone())?;

        // En-tête de 8 octets, puis 134 octets par écriture : le seuil est atteint à la deuxième.
        engine.put(b"k", &[0; 100], 1)?;
        engine.put(b"k", &[1; 100], 2)?;
        assert!(engine.sstables.is_empty());
        engine.put(b"k", &[2; 100], 3)?;
        assert_eq!(engine.sstables.len(), 1);
        engine.put(b"k", &[3; 100], 4)?;
        assert_eq!(engine.sstables.len(), 1);
        drop(engine);

        // Le journal relu compte aussi dans le seuil.
        let mut engine = LsmEngine::open_with_options(&temp_dir, options)?;
        engine.put(b"k", &[4; 100], 5)?;
        assert_eq!(engine.sstables.len(), 2);

        for timestamp in 1..=5u8 {
            assert_eq!(
                engine.get(b"k", u64::from(timestamp))?,
                Some(vec![timestamp - 1; 100])
            );
        }

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn failed_automatic_flush_rejects_the_write() -> Result<(), String> {
        let temp_dir = unique_temp_dir("auto-flush-failure");
        let options = EngineOptions {
            flush_threshold_bytes: 1,
        };
        let mut engine = LsmEngine::open_with_options(&temp_dir, options)?;
        engine.put(b"a", b"v", 1)?;

        let blocker = wal_path(&temp_dir, 1);
        fs::create_dir(&blocker).map_err(|error| error.to_string())?;
        assert!(engine.put(b"b", b"v", 1).is_err());
        drop(engine);
        fs::remove_dir(&blocker).map_err(|error| error.to_string())?;

        let engine = LsmEngine::open(&temp_dir)?;
        assert_eq!(engine.get(b"a", 1)?, Some(b"v".to_vec()));
        assert_eq!(engine.get(b"b", 1)?, None);

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }

    #[test]
    fn database_cannot_be_opened_twice() -> Result<(), String> {
        let temp_dir = unique_temp_dir("lock");
        let engine = LsmEngine::open(&temp_dir)?;
        let error = LsmEngine::open(&temp_dir).expect_err("second open must be refused");
        assert!(error.contains("already open"));

        drop(engine);
        LsmEngine::open(&temp_dir)?;

        fs::remove_dir_all(&temp_dir).map_err(|error| error.to_string())
    }
}
