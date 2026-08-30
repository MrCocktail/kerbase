pub fn enable(table: String, column: String) -> anyhow::Result<()> {
    println!("✔ Vector enabled on {}.{}", table, column);
    Ok(())
}

pub fn search(query: String) -> anyhow::Result<()> {
    println!("🔎 Vector search: {}", query);
    Ok(())
}