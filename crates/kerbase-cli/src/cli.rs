use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "kerbase")]
#[command(about = "Kerbase CLI - vector relational database")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    Init { name: String },
    Open { name: String },

    Sql { query: String },

    Vector {
        #[command(subcommand)]
        command: VectorCommands,
    },

    Status,

    Repl,
}

#[derive(Subcommand)]
pub enum VectorCommands {
    Enable { table: String, column: String },
    Search { query: String },
}

impl Cli {
    pub fn run(self) -> anyhow::Result<()> {
        match self.command {
            Commands::Init { name } => {
                crate::commands::init::run(name)
            }

            Commands::Open { name } => {
                crate::commands::open::run(name)
            }

            Commands::Sql { query } => {
                crate::commands::sql::run(query)
            }

            Commands::Vector { command } => {
                match command {
                    VectorCommands::Enable { table, column } => {
                        crate::commands::vector::enable(table, column)
                    }

                    VectorCommands::Search { query } => {
                        crate::commands::vector::search(query)
                    }
                }
            }

            Commands::Status => {
                crate::commands::status::run()
            }

            Commands::Repl => {
                crate::commands::repl::run()
            }
        }
    }
}