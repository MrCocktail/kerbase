//! Mesure le débit d'écriture de Kerbase, seul et par lot.
//!
//! ```bash
//! cargo run --release -p kerbase-core --example write_throughput -- [répertoire]
//! ```
//!
//! Le répertoire (par défaut, le répertoire courant) détermine le disque mesuré.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kerbase_core::{LsmEngine, WriteBatch};

/// Taille d'un embedding de 1536 dimensions en `f32`.
const VALUE_LEN: usize = 1536 * 4;
const DURATION: Duration = Duration::from_secs(5);

fn main() -> Result<(), String> {
    let parent = std::env::args_os().nth(1).map_or_else(|| PathBuf::from("."), PathBuf::from);

    println!("Valeurs de {VALUE_LEN} octets, {} s par mesure", DURATION.as_secs());
    for batch_size in [1, 10, 100, 1000] {
        measure(&parent, batch_size)?;
    }

    Ok(())
}

fn measure(parent: &Path, batch_size: u64) -> Result<(), String> {
    let dir = parent.join(format!("kerbase-bench-{}-{batch_size}", std::process::id()));
    fs::create_dir(&dir).map_err(|error| error.to_string())?;

    let result = write_for(&dir, batch_size);
    fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    let (written, elapsed) = result?;

    let per_second = written as f64 / elapsed.as_secs_f64();
    println!(
        "lots de {batch_size:>4} : {per_second:>8.0} écritures/s, {:>6.1} Mio/s",
        per_second * VALUE_LEN as f64 / (1024.0 * 1024.0)
    );

    Ok(())
}

fn write_for(dir: &Path, batch_size: u64) -> Result<(u64, Duration), String> {
    let mut engine = LsmEngine::open(dir)?;
    let value = vec![7u8; VALUE_LEN];
    let mut written = 0u64;
    let start = Instant::now();

    while start.elapsed() < DURATION {
        let mut batch = WriteBatch::new();
        for _ in 0..batch_size {
            batch.put(&written.to_be_bytes(), &value, 1);
            written += 1;
        }
        engine.write(batch)?;
    }

    Ok((written, start.elapsed()))
}
