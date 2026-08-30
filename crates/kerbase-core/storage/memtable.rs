// la mémoire
pub struct KeyVersion {
    pub user_key: Vec<u8>,
    pub timestamp: u64, // Crucial pour le Time Travel !
}

pub enum Value {
    Put(Vec<u8>),
    Tombstone, // Pour la suppression
}