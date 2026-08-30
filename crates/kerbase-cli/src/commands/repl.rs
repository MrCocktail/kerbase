pub fn run() -> anyhow::Result<()> {
    use std::io::{self, Write};

    loop {
        print!("kerbase> ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;

        let input = input.trim();

        if input == "exit" {
            break;
        }

        println!("executing: {}", input);
    }

    Ok(())
}