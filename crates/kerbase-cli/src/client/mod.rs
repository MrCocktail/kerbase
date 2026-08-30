pub struct KerbaseClient;

#[allow(dead_code)]
impl KerbaseClient {
    pub fn new() -> Self {
        Self
    }

    pub fn init(&self, name: &str) -> anyhow::Result<()> {
        println!("Creating database '{name}'...");
        Ok(())
    }

    pub fn open(&self, name: &str) -> anyhow::Result<()> {
        println!("Opening database '{name}'...");
        Ok(())
    }

    pub fn execute_sql(&self, query: &str) -> anyhow::Result<()> {
        println!("Executing SQL: {query}");
        Ok(())
    }

    pub fn vector_search(&self, query: &str) -> anyhow::Result<()> {
        println!("Vector search: {query}");
        Ok(())
    }
}