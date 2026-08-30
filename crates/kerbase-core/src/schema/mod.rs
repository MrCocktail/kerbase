//! Modèle relationnel en mémoire pour Kerbase.

use std::collections::HashSet;

/// Type de donnée pris en charge par le modèle relationnel.
#[derive(Debug, Clone, PartialEq)]
pub enum DataType {
    /// Entier signé 64 bits.
    Integer,
    /// Chaîne UTF-8.
    Text,
    /// Séquence d'octets arbitraires.
    Bytes,
}

/// Valeur littérale stockée dans un tuple.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    /// Entier signé 64 bits.
    Integer(i64),
    /// Chaîne UTF-8.
    Text(String),
    /// Séquence d'octets arbitraires.
    Bytes(Vec<u8>),
}

/// Définition d'une colonne de schéma.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// Nom de la colonne.
    pub name: String,
    /// Type de la colonne.
    pub data_type: DataType,
}

/// Erreurs possibles lors de la construction ou de la validation d'un schéma.
#[derive(Debug, Clone, PartialEq)]
pub enum SchemaError {
    /// Deux colonnes portent le même nom.
    DuplicateColumn(String),
    /// Le nombre de valeurs ne correspond pas au nombre de colonnes.
    InvalidColumnCount {
        /// Nombre attendu.
        expected: usize,
        /// Nombre reçu.
        found: usize,
    },
    /// Un type de valeur ne correspond pas au type de colonne.
    TypeMismatch {
        /// Nom de la colonne concernée.
        column: String,
        /// Type attendu par le schéma.
        expected: DataType,
        /// Type reçu dans le tuple.
        found: DataType,
    },
}

/// Résultat spécifique au module de schéma.
pub type SchemaResult<T> = Result<T, SchemaError>;

/// Définition immuable d'un schéma relationnel.
#[derive(Debug, Clone, PartialEq)]
pub struct Schema {
    columns: Vec<Column>,
}

impl Schema {
    /// Crée un schéma en vérifiant l'unicité des noms de colonnes.
    pub fn new(columns: Vec<Column>) -> SchemaResult<Self> {
        let mut seen = HashSet::with_capacity(columns.len());

        for column in &columns {
            if !seen.insert(column.name.clone()) {
                return Err(SchemaError::DuplicateColumn(column.name.clone()));
            }
        }

        Ok(Self { columns })
    }

    /// Retourne les colonnes du schéma dans leur ordre défini.
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Vérifie qu'un tuple respecte exactement la structure et les types du schéma.
    pub fn validate_tuple(&self, tuple: &Tuple) -> SchemaResult<()> {
        if tuple.values.len() != self.columns.len() {
            return Err(SchemaError::InvalidColumnCount {
                expected: self.columns.len(),
                found: tuple.values.len(),
            });
        }

        for (column, value) in self.columns.iter().zip(tuple.values.iter()) {
            let found = literal_type(value);
            if column.data_type != found {
                return Err(SchemaError::TypeMismatch {
                    column: column.name.clone(),
                    expected: column.data_type.clone(),
                    found,
                });
            }
        }

        Ok(())
    }
}

/// Ensemble de valeurs conformes à un schéma.
#[derive(Debug, Clone, PartialEq)]
pub struct Tuple {
    values: Vec<Literal>,
}

impl Tuple {
    /// Crée un tuple à partir d'une liste ordonnée de littéraux.
    pub fn new(values: Vec<Literal>) -> Self {
        Self { values }
    }
}

fn literal_type(literal: &Literal) -> DataType {
    match literal {
        Literal::Integer(_) => DataType::Integer,
        Literal::Text(_) => DataType::Text,
        Literal::Bytes(_) => DataType::Bytes,
    }
}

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
        ])
        .expect("schema should be valid");

        let valid_tuple = Tuple::new(vec![
            Literal::Integer(1),
            Literal::Text("Bruno".to_string()),
        ]);
        assert!(schema.validate_tuple(&valid_tuple).is_ok());

        let invalid_type_tuple = Tuple::new(vec![
            Literal::Text("1".to_string()),
            Literal::Text("Bruno".to_string()),
        ]);
        assert!(schema.validate_tuple(&invalid_type_tuple).is_err());

        let invalid_count_tuple = Tuple::new(vec![Literal::Integer(1)]);
        assert!(schema.validate_tuple(&invalid_count_tuple).is_err());
    }
}