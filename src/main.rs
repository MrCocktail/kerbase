use std::io::{self, Write};
use std::process;

// Structure principale de ton SGBD
struct KerbaseEngine {
    // C'est ici que tu ajouteras plus tard ton gestionnaire de pages (Buffer Manager)
    // et ton moteur de stockage (ex: B-Tree ou LSM-Tree)
    db_name: String,
}

impl KerbaseEngine {
    fn new(name: &str) -> Self {
        Self {
            db_name: name.to_string(),
        }
    }

    // Fonction centrale pour traiter les requêtes ou commandes système
    fn execute_statement(&self, statement: &str) {
        match statement.trim() {
            ".help" => println!("Commandes disponibles : .help, .exit"),
            cmd if cmd.starts_with('.') => println!("Commande système inconnue: {}", cmd),
            query => {
                // Modèle simplifié de traitement de requête
                println!("Moteur '{}' -> Analyse de la requête: \"{}\"", self.db_name, query);
                // C'est ici que viendra s'insérer ton Parser et ton Exécuteur
            }
        }
    }
}

fn main() {
    let engine = KerbaseEngine::new("kerbase_main");
    println!("Bienvenue dans kerbase v0.1.0");
    println!("Tapez '.help' pour obtenir la liste des commandes ou '.exit' pour quitter.");

    loop {
        print!("kerbase> ");
        if let Err(e) = io::stdout().flush() {
            eprintln!("Erreur lors du rafraîchissement du terminal : {}", e);
            process::exit(1);
        }

        let mut input = String::new();
        match io::stdin().read_line(&mut input) {
            Ok(0) => {
                // Gestion du EOF (Ctrl+D)
                println!("\nAu revoir !");
                break;
            }
            Ok(_) => {
                let trimmed = input.trim();
                if trimmed == ".exit" {
                    println!("Fermeture des fichiers de données... Au revoir !");
                    break;
                } else if !trimmed.is_empty() {
                    engine.execute_statement(trimmed);
                }
            }
            Err(error) => {
                eprintln!("Erreur de lecture de l'entrée : {}", error);
                break;
            }
        }
    }
}