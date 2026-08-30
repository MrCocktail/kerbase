// pub fn run(name: String) -> anyhow::Result<()> {
//     println!("✔ Creating database: {}", name);
//     Ok(())
// }

use crate::client::KerbaseClient;

pub fn run(name: String) -> anyhow::Result<()> {
    let client = KerbaseClient::new();
    client.init(&name)
}