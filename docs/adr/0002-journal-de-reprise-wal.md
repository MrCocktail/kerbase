# ADR 2: Journal de reprise (WAL) pour la durabilité des écritures

* **Statut** : Accepté
* **Date** : 2026-12-30
* **Auteur** : Bruno (Kerbase Core Team)

---

## Context
Dans `LsmEngine`, `put` et `delete` n'écrivent que dans la `MemTable`. Tout ce qui n'a pas été flushé avec `force_flush` est donc perdu à la fermeture ou lors d'un crash. L'[ADR 1](0001-choix-moteur-stockage-lsm-tree.md) prévoit une `MemTable` protégée par un WAL ; cet ADR en fixe les règles.

Principe retenu : une écriture va d'abord dans le journal, puis dans la `MemTable`. À l'ouverture, `LsmEngine::open` rejoue le journal pour reconstruire la `MemTable`.

## Decision

### 1. Garantie : `fsync` à chaque écriture
`put` et `delete` ne rendent la main qu'après la synchronisation du journal sur le disque. Une écriture confirmée survit à un crash de Kerbase et à une coupure de courant.

*Écarté* : un `fsync` périodique (les dernières écritures confirmées peuvent être perdues) et l'absence de `fsync` (aucune garantie en cas de coupure).

### 2. Format : un enregistrement est un lot atomique
Un enregistrement contient une ou plusieurs opérations. Il est rejoué en entier ou pas du tout. Une méthode d'écriture par lot (`LsmEngine::write`) permet d'écrire plusieurs opérations avec un seul `fsync`.

*Écarté* : une opération par enregistrement, car les transactions auraient imposé un changement de format.

### 3. Journal abîmé : réparer la fin, refuser le reste
À l'ouverture, un dernier enregistrement incomplet est retiré : c'est la trace normale d'un crash pendant une écriture jamais confirmée. Toute autre anomalie fait échouer l'ouverture. Des sommes de contrôle servent à détecter les anomalies.

*Écarté* : s'arrêter à la première anomalie et ouvrir quand même, ce qui pourrait perdre des écritures confirmées sans le signaler.

### 4. Fichiers : un journal par MemTable
Chaque journal porte le numéro de la SSTable que produira sa `MemTable`. Si la SSTable `N` existe, le journal `N` est périmé : il est supprimé sans être rejoué.

*Écarté* : un fichier unique vidé après chaque flush, qui gênerait un futur flush en arrière-plan.

### 5. Flush automatique à 64 Mio
Le moteur flushe la `MemTable` lorsque le seuil est atteint. Le seuil vaut 64 Mio par défaut et reste réglable. `force_flush` est conservé.

Le seuil porte sur la taille du journal, qui est connue exactement ; la `MemTable` occupe un peu plus en mémoire. Le flush a lieu au début de l'écriture suivante. S'il échoue, cette écriture est refusée sans avoir été appliquée.

*Écarté* : le flush uniquement manuel, qui laisserait grossir le journal et la `MemTable` sans limite.

### 6. Une seule ouverture à la fois
Un verrou sur le répertoire de données fait échouer une deuxième ouverture simultanée, y compris depuis le même processus.

*Écarté* : documenter l'interdiction sans la vérifier.

### 7. Échec sur le disque : arrêt des écritures
Après un échec de `fsync`, d'écriture du journal ou de flush, le moteur refuse toute écriture jusqu'à sa réouverture. Les lectures restent possibles.

* **`fsync`** : réessayer ne suffit pas, car le système peut avoir abandonné les données non écrites et annoncer ensuite un succès. Pour la même raison, l'ouverture recopie le journal relu dans un nouveau fichier synchronisé au lieu de continuer l'ancien.
* **Flush** : s'il échoue après avoir créé la SSTable `N`, le journal `N` sera jugé périmé à la réouverture. Continuer d'y écrire ferait perdre ces écritures.

Une écriture qui a renvoyé une erreur de journal peut réapparaître à la réouverture, si elle avait quand même atteint le disque.

### 8. Contraintes
Aucune dépendance n'est ajoutée et aucune signature publique existante n'est modifiée.

## Consequences

### Points positifs (Avantages)
* Une écriture confirmée n'est plus perdue à la fermeture, lors d'un crash ou d'une coupure de courant, tant que le disque respecte `fsync`.
* Le format prépare l'écriture atomique de plusieurs clés, utile aux transactions.
* La numérotation commune évite un fichier de métadonnées pour savoir quel journal rejouer.

### Points négatifs (Compromis & Risques)
* Chaque `put` attend le disque. Les imports massifs devront passer par l'écriture par lot.
* L'ouverture réécrit le journal, donc son coût dépend de la taille de celui-ci.
* Sans compaction, le flush automatique accumule des SSTables, ce qui ralentit peu à peu les lectures.
* Si le tout dernier enregistrement confirmé est corrompu sur le disque, il peut être impossible de le distinguer d'une écriture interrompue. Il serait alors retiré.
* Le verrou demande Rust 1.89 ou plus récent. Le code qui rouvre une base doit d'abord fermer le moteur précédent.
