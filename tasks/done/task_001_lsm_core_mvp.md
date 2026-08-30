# Task 001: Implémentation du Noyau LSM Minimal (MemTable, SSTable & Time-Travel API)

## Note de réalisation

Le noyau LSM minimal a été implémenté dans `kerbase-core` avec les types temporels `KeyVersion` et `Value`, une `MemTable` ordonnée par clé puis timestamp décroissant, une `SSTable` immuable avec index minimal sur disque, et l’API `LsmEngine` complète (`open`, `put`, `delete`, `get`, `force_flush`). Un test d’intégration couvre l’écriture, le flush disque, la réouverture et les requêtes time-travel.

---

## Context & Objective
Dans le cadre du pivot architectural de Kerbase vers un modèle LSM-Tree (Log-Structured Merge-tree), l'objectif de cette tâche est de poser les fondations du moteur de stockage immuable dans la crate `kerbase-core`. 
Ce composant doit nativement supporter le versionnage temporel (Time Travel) requis par la vision de Kerbase. À la fin de cette tâche, nous devons être capables d'insérer des données avec un timestamp et de les interroger à n'importe quel point dans le passé de manière déterministe.

---

## Technical Specifications

### 1. Key Encodings & Types (`crates/kerbase-core/src/storage/mod.rs`)
Les structures de données fondamentales doivent intégrer la dimension temporelle de manière transparente :

* **`KeyVersion`**: Représente une clé associée à un état temporel.
  * `user_key: Vec<u8>`
  * `timestamp: u64` (Représentation UNIX timestamp en secondes ou microsecondes)
* **`Value`**: Enum représentant l'état de la donnée.
  * `Put(Vec<u8>)`: Donnée active.
  * `Tombstone`: Marqueur de suppression.

### 2. MemTable (`crates/kerbase-core/src/storage/memtable.rs`)
* La `MemTable` sert de zone tampon d'écriture en mémoire.
* Elle doit s'appuyer sur un `std::collections::BTreeMap` standard pour cette phase MVP (mono-threadée).
* **Ordre de tri crucial** : Le tri du `BTreeMap` doit se faire par `user_key` croissant, puis par `timestamp` **décroissant** (Inversé). *Raison : Lors d'un scan, la version la plus récente de la clé doit être rencontrée en premier.*

### 3. SSTable Épurée (`crates/kerbase-core/src/storage/sstable.rs`)
* Permet la sérialisation de la `MemTable` sur le disque sous forme de fichier immuable.
* **Format binaire cible simplifié** :
  * Un bloc de données contenant une suite de structures : `[Key_Len (u32)][Key_Bytes][Timestamp (u64)][Value_Type (u8)][Value_Len (u32)][Value_Bytes]`.
  * Un Footer ou Index minimal à la fin du fichier stockant les couples `(user_key, offset)` pour optimiser la recherche par point sans scanner tout le fichier.

### 4. LSM Engine Manager (`crates/kerbase-core/src/lsm_engine.rs`)
Le point d'entrée central de la crate qui orchestre la `MemTable` et l'accès disque. L'API publique doit respecter cette signature :

```rust
pub struct LsmEngine {
    // État interne à définir (chemin du dossier de données, memtable courante, etc.)
}

impl LsmEngine {
    /// Ouvre ou crée un répertoire de base de données Kerbase
    pub fn open<P: AsRef<std::path::Path>>(path: P) -> Result<Self, String>;

    /// Insère ou met à jour une valeur associée à une clé à un instant T
    pub fn put(&mut self, key: &[u8], value: &[u8], timestamp: u64) -> Result<(), String>;

    /// Marque une clé comme supprimée à un instant T
    pub fn delete(&mut self, key: &[u8], timestamp: u64) -> Result<(), String>;

    /// Récupère la valeur d'une clé telle qu'elle existait à un instant T (Time Travel)
    /// Doit renvoyer la version la plus récente disponible où version.timestamp <= target_timestamp
    /// Si la version trouvée est un Tombstone, renvoyer Ok(None)
    pub fn get(&self, key: &[u8], target_timestamp: u64) -> Result<Option<Vec<u8>>, String>;

    /// Force le flush de la MemTable courante sur le disque sous forme de SSTable
    pub fn force_flush(&mut self) -> Result<(), String>;
}
```

---

## Constraints & Requirements
* **`No WAL / No Compaction Yet`** : Le Write-Ahead Log et l'algorithme de compaction sont explicitement hors-périmètre de cette tâche pour garantir une livraison rapide et focalisée. Le flush est déclenché manuellement via force_flush pour les tests disques.
* **`Error Handling`** : Utilise des Result propres. L'usage de unwrap() ou panic! dans le code de production (hors tests) est interdit.
* **`Zero Additional Dependencies`** : Interdiction d'ajouter des crates tierces pour la sérialisation (pas de Serde pour le format SSTable, utilise directement des encodages d'octets natifs comme `to_be_bytes() / from_be_bytes()`).

---

## Definition of Done (Criteria)
1. L'arborescence cible (storage/memtable.rs, storage/sstable.rs, lsm_engine.rs) est créée et correctement exposée par lib.rs.
2. Le code compile sans aucun warning avec les flags stricts du workspace.
3. Toutes les fonctions publiques possèdent une documentation d'API (Docstrings ///).
4. Le test d'intégration exact décrit dans `lsm_engine.rs` est écrit et passe avec succès (cargo test).