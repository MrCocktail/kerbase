# ADR 1: Choix d'une architecture LSM-Tree plutôt que B-Tree pour le moteur de stockage

* **Statut** : Accepté
* **Date** : 2026-07-09
* **Auteur** : Bruno (Kerbase Core Team)

---

## Context
Dans le cadre de la conception initiale de Kerbase, SGBD vecteur-relationnel, le choix de la structure de stockage sous-jacente est critique. Le moteur doit supporter de manière native deux piliers techniques :
1. **Le Time Travel** : Capacité à requêter l'état de la base de données à n'importe quel instant du passé.
2. **La recherche vectorielle** : Manipulation efficace d'index de grandes dimensions (IVF, HNSW) cohabitant avec les données relationnelles.

L'approche traditionnelle des SGBD relationnels (comme PostgreSQL ou SQLite) repose sur un **Buffer Pool** gérant des pages disques modifiées *in-place* (généralement via des structures de type B-Tree).

## Decision
Nous avons décidé d'écarter l'architecture classique de Buffer Pool / B-Tree au profit d'un moteur de type **LSM-Tree** (Log-Structured Merge-tree), similaire aux architectures de RocksDB ou Cassandra. 

Toutes les écritures seront collectées en mémoire dans une `MemTable` séquentielle avant d'être figées et écrites sur le disque dans des fichiers triés et strictement immuables (`SSTables`).

## Justification

### 1. Simplification radicale du "Time Travel"
Dans un B-Tree classique, les mises à jour se font *in-place*. Pour garder l'historique, il faut implémenter un système lourd de *Undo Logs* (comme MySQL) ou un processus complexe de nettoyage des lignes mortes (*Vacuum* dans PostgreSQL). 
Dans un LSM-Tree, les données sur le disque sont **immuables**. Un `UPDATE` est simplement un nouvel insert avec un timestamp plus récent. Un `DELETE` est l'écriture d'un marqueur de suppression (*Tombstone*). Le Time Travel devient presque gratuit au niveau de la couche d'exécution : il suffit d'ignorer lors du scan les clés dont le timestamp est supérieur à la cible demandée.

### 2. Adéquation avec Rust et Concurrence
Écrire un Buffer Pool thread-safe performant en Rust nécessite une gestion extrêmement fine et sujette aux deadlocks de verrous sur les pages mémoire (*Page Latches*). 
Le modèle LSM-Tree isole les écritures sur une structure en mémoire unique (`MemTable` protégée par un WAL), tandis que les lectures scannent des fichiers disques immuables. L'immuabilité des fichiers disques s'aligne parfaitement avec le modèle de concurrence et les règles de *ownership* de Rust.

### 3. Flexibilité pour les Index Vectoriels
Les index vectoriels ont du mal à s'insérer dans le format rigide de blocs/pages de taille fixe (ex: 8 Ko) des architectures B-Tree standard. Dans un modèle LSM, la génération des index complexes peut être déportée lors des phases de *Flush* ou de *Compaction*, permettant d'écrire des fichiers d'index vectoriels contigus et optimisés pour la mémoire parallèlement aux données relationnelles.

## Consequences

### Points positifs (Avantages)
* **Performance en écriture** : Les écritures se font en mémoire et séquentiellement sur le WAL, offrant un débit d'insertion maximal (idéal pour l'ingestion massive de données/embeddings).
* **Code plus lisible** : Pas de gestion complexe de remplacement de pages (LRU/CLOCK au niveau bloc), de pages *dirty* ou de fractionnement de nœuds B-Tree sur disque.
* **Historisation native** : L'historique n'est détruit que si la stratégie de *Compaction* décide explicitement de purger les versions obsolètes au-delà de la limite de rétention.

### Points négatifs (Compromis & Risques)
* **Amplification de lecture (Read Amplification)** : La recherche par point peut nécessiter de chercher dans la `MemTable` puis dans plusieurs fichiers `SSTable`. Ce point sera mitigé plus tard via l'ajout de filtres de Bloom (*Bloom Filters*) et d'un index de bloc efficace.
* **Processus de Compaction** : Un thread de tâche de fond permanent est nécessaire pour fusionner et nettoyer les `SSTables`. L'écriture de ce composant ajoutera une complexité lors des phases intermédiaires de la roadmap.