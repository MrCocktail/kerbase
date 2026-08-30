# Kerbase — Plan de développement (Lean Roadmap)

## Philosophie

L'objectif n'est pas de construire immédiatement un SGBD complet, mais de développer un **noyau robuste et incrémental**. Chaque phase doit produire un système fonctionnel sur lequel les suivantes viendront s'appuyer.

Le développement suit trois principes :

* Construire le minimum fonctionnel avant d'ajouter des fonctionnalités.
* Valider chaque couche avant de passer à la suivante.
* Concevoir chaque composant pour être extensible.

---

# 🚀 MVP — Obtenir une base de données fonctionnelle

## Phase 1 — Storage Engine & Transactions

### Objectif

Construire le cœur de Kerbase : un moteur capable de stocker des données de manière fiable et concurrente.

### Modules

* Gestion des fichiers
* MemTable (structure en mémoire)
* SSTable Writer/Reader (fichiers disques immuables)
* Compaction Manager minimal (qui fusionne les SSTables en tâche de fond)
* Catalog minimal
* WAL (Write-Ahead Log)
* Gestionnaire de transactions
* MVCC rudimentaire (inspiré de PostgreSQL)

### Résultat attendu

À la fin de cette phase, Kerbase est capable de :

* créer une base de données ;
* créer une table ;
* insérer des tuples ;
* lire les tuples ;
* gérer plusieurs transactions simples.

Aucune interface SQL n'est encore nécessaire.

---

## Phase 2 — Query Execution Engine

### Objectif

Développer le moteur d'exécution indépendamment de SQL.

Au lieu d'écrire un parser dès le départ, les requêtes seront construites directement en Rust via une API interne (Query Builder).

Exemple :

```rust
engine.insert(...)
engine.select(...)
engine.delete(...)
```

### Résultat attendu

Le moteur est capable d'exécuter :

* INSERT
* SELECT
* UPDATE
* DELETE

Toutes les opérations sont testées directement depuis le code Rust.

---

## Phase 3 — Interface SQL

### Objectif

Ajouter une interface utilisateur en SQL.

Plutôt que d'écrire un parser complet, Kerbase s'appuiera initialement sur une crate existante telle que **sqlparser-rs**.

Le parser produira un AST qui sera converti en appels au moteur d'exécution développé lors de la phase précédente.

### SQL minimal

* CREATE TABLE
* INSERT
* SELECT
* UPDATE
* DELETE

Le CLI devient alors un véritable client SQL.

---

# ✨ Fonctionnalités différenciantes

## Phase 4 — Moteur Vectoriel

### Objectif

Ajouter les capacités de recherche vectorielle.

### Fonctionnalités

* stockage d'embeddings ;
* calcul de similarité (cosinus) ;
* index vectoriel.

Pour la première version, un index **IVF (Inverted File Index)** sera privilégié afin de limiter la complexité de l'implémentation.

Une évolution vers **HNSW** est prévue dans une version ultérieure pour améliorer les performances et la précision.

---

## Phase 5 — Time Travel Engine

### Objectif

Exploiter le MVCC développé lors de la Phase 1 afin d'offrir un véritable historique des données.

### Fonctionnalités

* requêtes temporelles ;
* snapshots ;
* restauration ;
* historique configurable.

Exemple :

```sql
SELECT *
FROM users
AT TIMESTAMP '2026-07-04 10:30';
```

Le Time Travel n'est donc pas un mécanisme indépendant : il repose directement sur le système de versionnement du moteur.

---

# 🌐 Couche externe

## Phase 6 — Protocole de communication

### Objectif

Permettre aux applications de communiquer avec Kerbase.

Afin de limiter la complexité, une seule interface sera développée dans un premier temps.

* **Compatibilité avec le protocole PostgreSQL**, permettant d'utiliser immédiatement des outils comme DBeaver, DataGrip, TablePlus ou psql.
* **Postgres Wire Protocol** via la crate `pgwire`

---

# Évolutions futures

Une fois le MVP validé, Kerbase pourra progressivement intégrer :

* optimiseur de requêtes avancé ;
* nouveaux types d'index (B-Tree spécialisés, Bitmap, HNSW, etc.) ;
* système de plugins ;
* SDK officiels ;
* ORM natif ;
* authentification et RBAC ;
* réplication ;
* clustering ;
* sharding ;
* tableau de bord d'administration ;
* observabilité (logs, métriques, tracing).

---

# Vision

Kerbase a pour ambition de devenir un SGBD vecteur-relationnel moderne, construit autour d'un noyau extensible en Rust. Le projet privilégie une approche incrémentale : chaque fonctionnalité est développée sur des fondations déjà validées, garantissant un moteur cohérent, performant et évolutif.
