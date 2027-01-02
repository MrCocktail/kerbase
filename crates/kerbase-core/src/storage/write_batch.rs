use super::{KeyVersion, Value};

/// Lot d'écritures appliqué en entier ou pas du tout par `LsmEngine::write`.
///
/// Si une clé est écrite deux fois avec le même timestamp, la dernière opération l'emporte.
#[derive(Debug, Default, Clone)]
pub struct WriteBatch {
    entries: Vec<(KeyVersion, Value)>,
}

impl WriteBatch {
    /// Crée un lot vide.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ajoute une insertion ou une mise à jour au lot.
    pub fn put(&mut self, key: &[u8], value: &[u8], timestamp: u64) {
        self.push(key, timestamp, Value::Put(value.to_vec()));
    }

    /// Ajoute une suppression au lot.
    pub fn delete(&mut self, key: &[u8], timestamp: u64) {
        self.push(key, timestamp, Value::Tombstone);
    }

    /// Retourne le nombre d'opérations du lot.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Retourne `true` si le lot ne contient aucune opération.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn entries(&self) -> &[(KeyVersion, Value)] {
        &self.entries
    }

    pub(crate) fn into_entries(self) -> Vec<(KeyVersion, Value)> {
        self.entries
    }

    fn push(&mut self, key: &[u8], timestamp: u64, value: Value) {
        let key_version = KeyVersion {
            user_key: key.to_vec(),
            timestamp,
        };
        self.entries.push((key_version, value));
    }
}
