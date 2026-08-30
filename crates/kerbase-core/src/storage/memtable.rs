use std::collections::BTreeMap;

use super::{KeyVersion, Value};

/// Zone tampon en mémoire pour les écritures récentes.
#[derive(Debug, Default, Clone)]
pub struct MemTable {
    entries: BTreeMap<KeyVersion, Value>,
}

impl MemTable {
    /// Crée une MemTable vide.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Retourne `true` si la MemTable ne contient aucune entrée.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Insère une version arbitraire dans la MemTable.
    pub fn insert(&mut self, user_key: Vec<u8>, timestamp: u64, value: Value) {
        let key_version = KeyVersion { user_key, timestamp };
        self.entries.insert(key_version, value);
    }

    /// Insère ou met à jour une valeur active.
    pub fn put(&mut self, user_key: &[u8], value: &[u8], timestamp: u64) {
        self.insert(user_key.to_vec(), timestamp, Value::Put(value.to_vec()));
    }

    /// Marque une clé comme supprimée à un instant donné.
    pub fn delete(&mut self, user_key: &[u8], timestamp: u64) {
        self.insert(user_key.to_vec(), timestamp, Value::Tombstone);
    }

    /// Récupère la version la plus récente d'une clé avant ou à l'instant demandé.
    pub fn latest_visible(&self, user_key: &[u8], target_timestamp: u64) -> Option<(u64, &Value)> {
        let start = KeyVersion {
            user_key: user_key.to_vec(),
            timestamp: u64::MAX,
        };
        let end = KeyVersion {
            user_key: user_key.to_vec(),
            timestamp: 0,
        };

        self.entries
            .range(start..=end)
            .find(|(key_version, _)| key_version.timestamp <= target_timestamp)
            .map(|(key_version, value)| (key_version.timestamp, value))
    }

    /// Retourne une photographie clonée et triée des entrées de la MemTable.
    pub fn snapshot(&self) -> Vec<(KeyVersion, Value)> {
        self.entries
            .iter()
            .map(|(key_version, value)| (key_version.clone(), value.clone()))
            .collect()
    }
}