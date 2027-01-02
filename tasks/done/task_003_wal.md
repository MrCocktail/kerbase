# Task 003: Journal de reprise (WAL)

> **Statut** : plan validé le 2027-01-01. Parties A (durabilité) et B (flush automatique) réalisées.

## Context & Objective
Rendre durable toute écriture confirmée par `LsmEngine`, selon les décisions de l'[ADR 2](../../docs/adr/0002-journal-de-reprise-wal.md).

---

## Précisions validées avec ce plan
Ces points ont été reportés dans l'ADR.

1. **Arrêt des écritures élargi.** L'ADR le prévoit après un échec de `fsync`. Le plan l'applique à tout échec d'écriture du journal ou de flush. Par exemple, si un flush échoue juste après avoir créé la SSTable `N`, continuer d'écrire dans le journal `N` ferait perdre ces écritures à la réouverture, puisque ce journal serait jugé périmé. Les lectures restent possibles.
2. **Résultat incertain après une erreur.** Une écriture qui renvoie une erreur de journal peut réapparaître après réouverture, si elle avait quand même atteint le disque.
3. **Seuil mesuré sur le journal.** Le seuil de 64 Mio porte sur la taille du fichier journal, qui est connue exactement. La `MemTable` occupe un peu plus en mémoire.
4. **Moment du flush automatique.** Il a lieu au début de l'écriture suivante. S'il échoue, cette écriture est refusée sans avoir été appliquée.

---

## Technical Specifications

### 1. API publique
Ajouts uniquement ; `open`, `put`, `delete`, `get` et `force_flush` gardent leur signature.

```rust
let mut batch = WriteBatch::new();
batch.put(b"users:1", b"alice", 1000);
batch.delete(b"users:2", 1000);
engine.write(batch)?; // atomique, un seul fsync

let options = EngineOptions { flush_threshold_bytes: 16 * 1024 * 1024 };
let engine = LsmEngine::open_with_options(path, options)?;
```

`put` et `delete` deviennent des lots d'une opération. Un lot vide ne fait rien. Les tailles (clé, valeur, lot) sont vérifiées avant toute écriture : elles sont codées sur `u32`, et une conversion silencieuse abîmerait le fichier.

### 2. Format du journal
Fichier `wal-{id sur 20 chiffres}.log`, entiers en big-endian comme les SSTables.

```text
Fichier        : [magic "KERBWAL" (7 octets)][version (u8) = 1] puis des enregistrements
Enregistrement : [payload_len (u32)][payload_crc (u32)][header_crc (u32)][payload]
Payload        : [op_count (u32)] puis op_count opérations
Opération      : même encodage qu'une entrée de SSTable
```

* `payload_crc` couvre le payload ; `header_crc` couvre les 8 octets qui le précèdent.
* CRC-32 (IEEE) écrit dans le projet, sans dépendance.
* L'encodage des entrées, aujourd'hui dans `sstable.rs`, passe dans un module commun. Le format des SSTables ne change pas.
* Un journal est créé dans un fichier `.tmp`, synchronisé, puis renommé. Son en-tête est donc toujours complet.

### 3. Écriture
1. Refuser si les écritures sont arrêtées ; vérifier les tailles.
2. Flusher si le journal a atteint le seuil.
3. Écrire l'enregistrement en un seul appel, puis `sync_data`.
4. Appliquer le lot à la `MemTable` et rendre la main.

### 4. Flush de la MemTable `N`
1. Créer la SSTable `N` (déjà synchronisée et renommée par `SSTable::create`).
2. Créer le journal `N+1`.
3. Remplacer la `MemTable` et le journal actifs.
4. Supprimer le journal `N`. Un échec ici est sans gravité : la prochaine ouverture le supprimera.

Un crash avant la fin de l'étape 1 laisse le journal `N` à rejouer. Après, la SSTable `N` fait foi.

### 5. Ouverture
1. Créer le répertoire si besoin, puis prendre le verrou sur le fichier `LOCK`.
2. Charger les SSTables. Le journal attendu porte le numéro `next_sstable_id`.
3. Supprimer les journaux de numéro inférieur, et refuser l'ouverture s'il en existe un de numéro supérieur : une SSTable manque.
4. Rejouer le journal attendu, ou le créer s'il n'existe pas. Une base antérieure au WAL s'ouvre donc sans migration.
5. Recopier la partie valide du journal rejoué dans un nouveau fichier synchronisé, puis renommé, avant d'accepter des lectures. Un crash de Kerbase a pu laisser un enregistrement complet mais pas encore synchronisé et, après un échec de `fsync`, resynchroniser le même fichier ne garantirait rien.

**Traitement d'une anomalie.** Une écriture non confirmée est toujours la dernière du journal. On en déduit la règle suivante :

| Anomalie | Condition | Action |
| :--- | :--- | :--- |
| En-tête valide, payload incomplet ou invalide | L'enregistrement atteint ou dépasse la fin du fichier | Tronquer |
| En-tête valide, payload invalide | Il reste des octets après l'enregistrement | Refuser l'ouverture |
| En-tête incomplet ou invalide | Aucun enregistrement valide plus loin | Tronquer |
| En-tête invalide | Un enregistrement valide existe plus loin | Refuser l'ouverture |
| CRC valides, contenu indécodable | Toujours | Refuser l'ouverture |

L'erreur de refus indique le fichier et la position. La troncature se fait lors de la recopie de l'étape 5 : un journal refusé n'est jamais modifié.

---

## Étapes

### Partie A : durabilité (réalisée)
1. Extraire l'encodage des entrées dans `storage/codec.rs` et ajouter le CRC-32 (`storage/crc32.rs`).
2. Écrire `storage/wal.rs` : création, ajout, relecture, réparation de la fin.
3. Ajouter le verrou, et `rust-version = "1.89"` dans les `Cargo.toml` des crates. Adapter les trois tests qui rouvrent une base encore ouverte.
4. Brancher le journal dans `LsmEngine` : ouverture, écriture, flush, arrêt des écritures.
5. Ajouter `WriteBatch` et `LsmEngine::write`.

### Partie B : flush automatique (réalisée)
1. Ajouter `EngineOptions`, `open_with_options` et le seuil.
2. Ajouter un petit exemple qui mesure le débit de `put` seul et par lot, à lancer sur le ThinkPad :
   `cargo run --release -p kerbase-core --example write_throughput`.

La partie A est utilisable seule : le journal grossit alors jusqu'au prochain `force_flush`, comme la `MemTable` aujourd'hui.

---

## Tests
* **Durabilité** : écrire, fermer sans flush, rouvrir, relire, y compris les suppressions et les lectures dans le passé.
* **Fin tronquée** : couper le dernier enregistrement à chaque octet possible. Les précédents doivent être intacts, et une nouvelle écriture doit survivre à une réouverture.
* **Corruption** : modifier chaque octet d'un enregistrement suivi d'un autre. L'ouverture doit échouer.
* **Atomicité** : un lot coupé au milieu ne laisse aucune opération visible.
* **Crash pendant un flush** : reproduire l'état du disque après chaque étape de la section 4, puis rouvrir.
* **Journal périmé** : il ne doit jamais masquer une valeur plus récente écrite avec la même clé et le même timestamp.
* **Échec d'écriture** : l'écriture en erreur n'est pas visible, les suivantes sont refusées et les lectures fonctionnent.
* **Verrou** : la deuxième ouverture échoue, puis réussit une fois le premier moteur fermé.
* **Compatibilité** : une base contenant seulement des SSTables s'ouvre normalement.
* **Seuil** (partie B) : le flush se déclenche et toutes les données restent lisibles.

Une vraie coupure de courant n'est pas couverte par ces tests : ils reproduisent l'état des fichiers qu'elle peut laisser.

## Hors périmètre
Compaction, flush en arrière-plan, écritures concurrentes, transactions et ajout de sommes de contrôle aux SSTables.

## Definition of Done (Criteria)
* `cargo test --workspace` passe, sans warning ajouté.
* Toute API publique ajoutée est documentée.
* Aucun `unwrap()` ni `panic!` hors des tests, aucune dépendance ajoutée.
* L'ADR 2 reprend les précisions validées, et cette tâche passe dans `tasks/done/`.
