# Task 002: Implémentation du Modèle Relationnel en Mémoire (Schema & Tuple)

## Note de réalisation

Le module `schema` a été ajouté dans `kerbase-core` avec `DataType`, `Literal`, `Column`, `Schema`, `Tuple`, `SchemaError` et `SchemaResult`. La validation des invariants couvre l’unicité des noms de colonnes, le comptage strict des valeurs et la correspondance des types, avec tests unitaires intégrés et validation `cargo test` réussie.

---

## Context & Objective
Dans le cadre du développement de la couche relationnelle de Kerbase, cette tâche consiste à poser les structures fondamentales en mémoire pour représenter les données typées. Nous implémentons les concepts de `Literal`, `Tuple` et `Schema` dans un nouveau module dédié, sans aucune logique de persistance ou d'exécution pour le moment.

---

## Technical Specifications

### 1. Data Structures (`crates/kerbase-core/src/schema/mod.rs`)

Vous devez implémenter les types suivants avec une visibilité publique (`pub`) :

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum DataType {
    Integer,
    Text,
    Bytes,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Integer(i64),
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub data_type: DataType,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schema {
    columns: Vec<Column>,
}
pub fn columns(&self) -> &[Column]

#[derive(Debug, Clone, PartialEq)]
pub struct Tuple {
    values: Vec<Literal>,
}
```

## API Contract & Required Methods
### Implémentation de Schema
```rust
#[derive(Debug, PartialEq)]
pub enum SchemaError {
    DuplicateColumn(String),
    InvalidColumnCount {
        expected: usize,
        found: usize,
    },
    TypeMismatch {
        column: String,
        expected: DataType,
        found: DataType,
    },
}
pub type SchemaResult<T> = Result<T, SchemaError>;
```

### Constructeur avec validation des invariants. Doit retourner une erreur si deux colonnes ont le même nom.
```rust
pub fn validate_tuple(&self, tuple: &Tuple) -> Result<(), String>
// Crée un type d'erreur au lieu d'utiliser <String>
// Cette méthode ne modifie jamais ni le Schema, ni le Tuple
```

### Vérifie la conformité d'un Tuple par rapport au schéma.

Implémentation de Tuple
```rust
pub fn new(values: Vec<Literal>) -> Self
```
Constructeur simple.

## Invariants & Rules
* Unique Column Names: Un Schema ne peut pas contenir deux colonnes portant le même nom (insensible ou sensible à la casse selon les standards Rust, restons sur sensible à la casse).

* Strict Type Matching: Lors de validate_tuple, le nombre de valeurs dans le Tuple doit correspondre exactement au nombre de colonnes du Schema. Le type de chaque Literal doit correspondre au DataType défini au même index dans le schéma :

    * `Literal::Integer → DataType::Integer`

    * `Literal::Text → DataType::Text`

    * `Literal::Bytes → DataType::Bytes`

* Immutability: Une fois instanciés, le schéma d'une table et le type de ses colonnes sont immuables.

## Architecture Constraints
* Current Architecture: Respecter strictement la structure en workspace. Créer le sous-module schema dans crates/kerbase-core/src/schema/mod.rs et l'exposer publiquement dans crates/kerbase-core/src/lib.rs.

* No Side Effects: Ne pas modifier LsmEngine ou les modules de stockage existants.

* No External Dependencies: Interdiction d'ajouter des crates externes au projet.

* Documentation & Cleanliness: Toute API publique doit posséder des docstrings (///). Aucun unwrap() ou panic! dans le code de production.

## Definition of Done (Criteria)
* Le module schema compile sans aucun warning.

* Les invariants (noms uniques, validation des types et des longueurs) sont explicitement implémentés et testés via des tests unitaires isolés.

* Le bloc de tests de validation suivant est présent dans crates/kerbase-core/src/schema/mod.rs et s'exécute avec succès via cargo test.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_schema_creation_and_duplicate_validation() {
        let cols = vec![
            Column { name: "id".to_string(), data_type: DataType::Integer },
            Column { name: "name".to_string(), data_type: DataType::Text },
        ];
        assert!(Schema::new(cols).is_ok());

        let invalid_cols = vec![
            Column { name: "id".to_string(), data_type: DataType::Integer },
            Column { name: "id".to_string(), data_type: DataType::Text },
        ];
        assert!(Schema::new(invalid_cols).is_err());
    }

    #[test]
    fn test_tuple_validation_against_schema() {
        let schema = Schema::new(vec![
            Column { name: "id".to_string(), data_type: DataType::Integer },
            Column { name: "name".to_string(), data_type: DataType::Text },
        ]).unwrap();

        // Valide
        let valid_tuple = Tuple::new(vec![
            Literal::Integer(1),
            Literal::Text("Bruno".to_string()),
        ]);
        assert!(schema.validate_tuple(&valid_tuple).is_ok());

        // Invalide : Mauvais type
        let invalid_type_tuple = Tuple::new(vec![
            Literal::Text("1".to_string()),
            Literal::Text("Bruno".to_string()),
        ]);
        assert!(schema.validate_tuple(&invalid_type_tuple).is_err());

        // Invalide : Compte de colonnes incorrect
        let invalid_count_tuple = Tuple::new(vec![
            Literal::Integer(1),
        ]);
        assert!(schema.validate_tuple(&invalid_count_tuple).is_err());
    }
}
```

## Future compatibility
Les structures définies ici seront réutilisées ultérieurement par :

``le moteur d'exécution``,

``le moteur de stockage``,

``le parser SQL``,

``le moteur vectoriel``.

Elles doivent donc rester génériques et ne contenir aucune logique métier.

## Performance expectations

Schema::validate_tuple()

Time complexity: O(n)

Space complexity: O(1) hors pile d'appel.

## Out of Scope

Cette tâche ne doit PAS implémenter :

- la sérialisation
- le stockage disque
- le Query Builder
- les opérateurs relationnels
- le SQL
- le MVCC
- le Time Travel