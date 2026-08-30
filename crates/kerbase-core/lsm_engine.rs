// Chef d'orchestre
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir; // Si tempfile est déjà dans le workspace, sinon utilise un dossier local './test_db_tmp' à nettoyer.

    #[test]
    fn test_ecriture_lecture_lsm() {
        // 1. Initialiser le moteur dans un dossier temporaire
        let temp_dir = TempDir::new().unwrap();
        let mut engine = LsmEngine::open(temp_dir.path()).unwrap();

        // 2. Insérer une donnée avec un timestamp simulé
        engine.put(b"user_101", b"Bruno - Version 1", 1719888000).unwrap();

        // 3. Lire la donnée actuelle
        let res = engine.get(b"user_101", 1719888000).unwrap();
        assert_eq!(res, Some(b"Bruno - Version 1".to_vec()));

        // 4. Mettre à jour (Time Travel test)
        engine.put(b"user_101", b"Bruno - Version 2", 1719889000).unwrap();

        // 5. Vérifier qu'on peut lire dans le passé !
        let past_res = engine.get(b"user_101", 1719888005).unwrap();
        assert_eq!(past_res, Some(b"Bruno - Version 1".to_vec()));
    }

    #[test]
    fn test_kerbase_lsm_time_travel_core() {
        let db_dir = "./test_db_mvp_run";
        if std::path::Path::new(db_dir).exists() {
            std::fs::remove_dir_all(db_dir).unwrap();
        }

        let mut engine = LsmEngine::open(db_dir).unwrap();

        // T1 : Insertion initiale
        engine.put(b"user_42", b"Alice V1", 1000).unwrap();

        // T2 : Lecture immédiate au temps présent (1000) et dans le futur (1005)
        assert_eq!(engine.get(b"user_42", 1000).unwrap(), Some(b"Alice V1".to_vec()));
        assert_eq!(engine.get(b"user_42", 1005).unwrap(), Some(b"Alice V1".to_vec()));

        // T3 : Lecture dans le passé pré-insertion (500) -> doit être vide
        assert_eq!(engine.get(b"user_42", 500).unwrap(), None);

        // T4 : Mise à jour de la donnée à T=2000
        engine.put(b"user_42", b"Alice V2", 2000).unwrap();

        // T5 : Validation du Time Travel (Isolation temporelle)
        assert_eq!(engine.get(b"user_42", 1500).unwrap(), Some(b"Alice V1".to_vec()));
        assert_eq!(engine.get(b"user_42", 2500).unwrap(), Some(b"Alice V2".to_vec()));

        // T6 : Flush forcé sur le disque et re-validation après persistance
        engine.force_flush().unwrap();
        assert_eq!(engine.get(b"user_42", 1500).unwrap(), Some(b"Alice V1".to_vec()));
        assert_eq!(engine.get(b"user_42", 2500).unwrap(), Some(b"Alice V2".to_vec()));

        // Nettoyage
        std::fs::remove_dir_all(db_dir).unwrap();
    }
}