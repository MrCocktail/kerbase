# Task 002: Implémentation du Moteur d'Exécution Relationnel Minimal (Query Builder & Execution Plans)

## Context & Objective
Maintenant que `LsmEngine` sait stocker et relire des clés/valeurs brutes avec support du temps, nous devons ajouter une couche d'abstraction relationnelle. Cette tâche consiste à implémenter un moteur d'exécution minimal capable de manipuler des "Tables" et des "Lignes" (Tuples) au lieu de simples paires d'octets, en passant par un Query Builder programmatique en Rust.

---

## Technical Specifications

### 1. Modèle Relationnel Basique (`crates/kerbase-core/src/schema/mod.rs`)
Pour manipuler des données relationnelles, nous avons besoin de types structurés :
* **`Literal`**: Un enum représentant une valeur typée (`Integer(i64)`, `Text(String)`,`Bytes(Vec<u8>)`).
* **`Tuple`**: Un vecteur de `Literal` représentant une ligne de base de données.
* **`Schema`**: Une liste de colonnes avec leur nom et leur type.

*Note de sérialisation pour le MVP :* Pour stocker un `Tuple` dans notre `LsmEngine` (qui ne prend que des `&[u8]`), implémentez un encodage/décodage binaire simple et linéaire dans `storage` ou `schema` (ex: stocker la taille de chaque champ suivie de ses octets, sans dépendance externe).

### 2. Les Plans d'Exécution (`crates/kerbase-core/src/execution/plan.rs`)
Les requêtes doivent être représentées sous forme d'un arbre d'opérateurs (modèle Volcano/Iterator classique). Chaque opérateur possède une méthode `next()` qui renvoie le tuple suivant.

Définissez les opérateurs minimaux :
* **`ScanOp`**: Scanne les données brutes d'une table depuis le `LsmEngine`.
* **`FilterOp`**: Reçoit un opérateur enfant et applique un prédicat (ex: `colonne == valeur`).
* **`ProjectOp`**: Reçoit un opérateur enfant et ne garde/réorganise que certaines colonnes.

### 3. Le Query Builder (`crates/kerbase-core/src/execution/builder.rs`)
Pour éviter d'utiliser du SQL, le point d'entrée utilisateur pour ce sprint sera une API fluide dans `crates/kerbase-core/src/lib.rs`.

Exemple d'API cible :
```rust
let plan = QueryBuilder::new()
    .select(vec!["id", "name"])
    .from("users")
    .where_clause("age", Op::GreaterThan, Literal::Integer(21))
    .build();
```

## Constraints & Requirements
* Intégration du Time Travel : La méthode d'exécution du plan (ex: .execute(target_timestamp)) doit propager le timestamp demandé jusqu'au ScanOp sous-jacent pour que le LsmEngine lise la bonne version historique des données.

* Zéro dépendance additionnelle : Continuez à utiliser uniquement les outils natifs de Rust pour la sérialisation des tuples et les expressions.

## Definition of Done (Criteria)
* Les modules schema et execution sont créés, testés et isolés.
* Le code compile sans warnings.
* Le test d'intégration suivant est écrit et passe avec succès.
* Test à intégrer dans crates/kerbase-core/src/execution/mod.rs

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsm_engine::LsmEngine;

    #[test]
    fn test_query_engine_execution_and_time_travel() {
        let db_dir = "./test_db_query_engine";
        if std::path::Path::new(db_dir).exists() {
            std::fs::remove_dir_all(db_dir).unwrap();
        }

        // 1. Initialisation du moteur relationnel (qui encapsule LsmEngine)
        // Pour le MVP, on suppose qu'une table "users" a un schéma fixe : id (Int), name (Text), age (Int)
        let mut kv_engine = LsmEngine::open(db_dir).unwrap();
        
        // Simuler des insertions de tuples convertis en octets à T=1000
        // Tuple: [1, "Alice", 20]
        let tuple_1 = serialize_tuple(vec![Literal::Integer(1), Literal::Text("Alice".to_string()), Literal::Integer(20)]);
        kv_engine.put(b"users:1", &tuple_1, 1000).unwrap();

        // Tuple: [2, "Bob", 25]
        let tuple_2 = serialize_tuple(vec![Literal::Integer(2), Literal::Text("Bob".to_string()), Literal::Integer(25)]);
        kv_engine.put(b"users:2", &tuple_2, 1000).unwrap();

        // 2. À T=2000, Alice fête ses 22 ans -> Update [1, "Alice", 22]
        let tuple_1_updated = serialize_tuple(vec![Literal::Integer(1), Literal::Text("Alice".to_string()), Literal::Integer(22)]);
        kv_engine.put(b"users:1", &tuple_1_updated, 2000).unwrap();

        // 3. Construction de la requête via QueryBuilder : 
        // SELECT name, age FROM users WHERE age > 21
        let query = QueryBuilder::new()
            .from("users")
            .filter("age", Op::GreaterThan, Literal::Integer(21))
            .project(vec!["name", "age"]);

        // 4. Exécution au temps présent (T=2500) -> Bob (25) et Alice (22) doivent matcher
        let results_present = query.execute(&kv_engine, 2500).unwrap();
        assert_eq!(results_present.len(), 2); // Alice et Bob

        // 5. Exécution dans le passé (T=1500) -> Seul Bob (25) doit matcher car Alice avait 20 ans
        let results_past = query.execute(&kv_engine, 1500).unwrap();
        assert_eq!(results_past.len(), 1); 
        assert_eq!(results_past[0], vec![Literal::Text("Bob".to_string()), Literal::Integer(25)]);

        std::fs::remove_dir_all(db_dir).unwrap();
    }
}
```