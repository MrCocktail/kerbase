//! Types de stockage fondamentaux pour le moteur LSM minimal.

mod codec;
mod crc32;
pub(crate) mod files;
mod memtable;
mod sstable;
pub(crate) mod wal;
mod write_batch;

pub use memtable::MemTable;
pub use sstable::SSTable;
pub use write_batch::WriteBatch;

use std::cmp::Ordering;

/// Clé logique associée à un instant précis.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyVersion {
    /// Clé utilisateur.
    pub user_key: Vec<u8>,
    /// Horodatage associé à cette version.
    pub timestamp: u64,
}

impl Ord for KeyVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.user_key.cmp(&other.user_key) {
            Ordering::Equal => other.timestamp.cmp(&self.timestamp),
            ordering => ordering,
        }
    }
}

impl PartialOrd for KeyVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// État d'une valeur stockée.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    /// Valeur active.
    Put(Vec<u8>),
    /// Marqueur de suppression.
    Tombstone,
}