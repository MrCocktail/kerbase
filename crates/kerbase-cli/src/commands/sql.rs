pub fn run(query: String) -> anyhow::Result<()> {
    println!("▶ Executing SQL: {}", query);

    // plus tard:
    // client.execute_sql(&query)

    Ok(())
}