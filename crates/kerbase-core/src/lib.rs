//! Noyau de stockage minimal de Kerbase.

pub mod lsm_engine;
pub mod schema;
pub mod storage;

pub use lsm_engine::{EngineOptions, LsmEngine};
pub use schema::{Column, DataType, Literal, Schema, SchemaError, SchemaResult, Tuple};
pub use storage::{KeyVersion, MemTable, SSTable, Value, WriteBatch};

/// Marqueur historique du noyau Kerbase.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Kerbase;