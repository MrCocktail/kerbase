# Kerbase — Plan de développement (Lean Roadmap)

## Philosophie
L'objectif est de construire un SGBD vecteur-relationnel moderne de manière incrémentale à partir d'un noyau robuste en Rust. Chaque phase doit produire un système minimal fonctionnel sur lequel les couches supérieures viennent s'appuyer, en validant rigoureusement la stabilité avant toute extension.

---

## 🚀 MVP — Moteur de base fonctionnel

### Phase 1 — Storage Engine & Transactions (LSM-Tree Core)
* **Objectif** : Bâtir le cœur du stockage immuable persistant et la gestion de la concurrence.
* **Composants** :
  * `MemTable` (Stockage en mémoire via structures triées).
  * `SSTable` (Format binaire immuable sur disque avec index de recherche).
  * `WAL` (Write-Ahead Log pour la durabilité).
  * `MVCC` natif basé sur le couple `(Clé, Timestamp)`.
* **Livrable** : API Rust interne permettant des opérations d'écriture et de lecture simples avec isolation temporelle (sans SQL).

### Phase 2 — Query Execution Engine
* **Objectif** : Développer l'exécuteur de requêtes indépendamment de l'interface utilisateur.
* **Composants** :
  * API programmatique Rust (`Query Builder` interne).
  * Opérateurs d'exécution : `INSERT`, `SELECT`, `UPDATE`, `DELETE`.
* **Livrable** : Moteur capable d'exécuter des plans de requêtes relationnels basiques testés unitairement en Rust.

### Phase 3 — Interface SQL & Protocole
* **Objectif** : Ouvrir Kerbase au monde extérieur via une interface SQL standard.
* **Composants** :
  * Intégration de `sqlparser-rs` pour la génération de l'AST.
  * Traducteur AST $\rightarrow$ Plan d'exécution de la Phase 2.
  * Implémentation du protocole réseau de PostgreSQL (*Postgres Wire Protocol*) via une crate légère (ex: `pgwire`).
* **Livrable** : CLI Kerbase fonctionnel et possibilité de connecter un outil tiers (DBeaver, TablePlus, `psql`) pour requêter la base.

---

## ✨ Fonctionnalités différenciantes

### Phase 4 — Moteur Vectoriel
* **Objectif** : Introduire le stockage et la recherche d'embeddings IA.
* **Composants** :
  * Type de donnée `Vector` natif.
  * Fonctions de distance (Cosinus, Euclidienne).
  * Index vectoriel initial de type **IVF** (Inverted File Index) pour sa simplicité d'écriture, avec transition prévue vers **HNSW**.
* **Livrable** : Requêtes hybrides combinant filtres relationnels et similarité vectorielle.

### Phase 5 — Time Travel Engine
* **Objectif** : Exposer la puissance du stockage immuable LSM pour interroger le passé.
* **Composants** :
  * Syntaxe SQL `AT TIMESTAMP 'YYYY-MM-DD HH:MM:SS'`.
  * Gestion fine de la rétention des données et configuration du *Compaction Manager* pour préserver l'historique requis.
* **Livrable** : Capacité de requêter des états passés de la base de données sans overhead de performance majeur.

---

## 🌐 Évolutions futures (Post-MVP)
* Optimiseur de requêtes avancé (Cost-Based Optimizer).
* Indexation secondaire avancée (B-Trees spécialisés, Bitmaps).
* Système de plugins et extensions.
* Sécurité (RBAC, Chiffrement TLS).
* Haute disponibilité (Réplication synchrone/asynchrone, Consensus Raft).
* Outillage (Dashboard Web, Observabilité OpenTelemetry, Profiling).