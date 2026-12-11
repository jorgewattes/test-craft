//! Versioned local database. JSON remains the interchange/legacy format.
use crate::model::{categories, examples, read_bank, Bank, Question};
use rusqlite::{params, Connection, TransactionBehavior};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};

pub struct BankStore {
    connection: Connection,
    revision: i64,
    read_only: bool,
}

/// Read the application's current bank without creating/migrating it or acquiring
/// a write transaction. A revision query avoids reloading unchanged payloads.
pub struct BankReader(BankStore);
impl BankReader {
    pub fn open(directory: &Path) -> Result<Self, String> {
        let connection = Connection::open_with_flags(
            directory.join("banco.sqlite3"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ).map_err(|e| format!("Não foi possível ler o banco existente: {e}. Confira --data-dir e abra/importar o banco no aplicativo primeiro."))?;
        connection.busy_timeout(Duration::from_millis(150)).map_err(|e| e.to_string())?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if version != 1 { return Err("Versão do banco incompatível. Atualize o aplicativo e o servidor MCP.".into()); }
        Ok(Self(BankStore { connection, revision: -1, read_only: true }))
    }
    pub fn refresh(&mut self) -> Result<Option<(Bank, i64)>, String> {
        let revision: i64 = self.0.connection.query_row("SELECT revision FROM bank_meta WHERE singleton=1", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if revision == self.0.revision { return Ok(None); }
        let bank = self.0.load()?;
        Ok(Some((bank, self.0.revision)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn memory() -> BankStore {
        BankStore::configure(Connection::open_in_memory().unwrap()).unwrap()
    }
    fn folder(label: &str) -> std::path::PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("checks")
            .join(format!(
                "storage-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    #[test]
    fn migration_keeps_legacy_and_reopens_full_payload_and_empty_categories() {
        let dir = folder("migration");
        let mut bank = examples();
        bank.category_labels.push("Vazia/Subcategoria".into());
        bank.questions[0].id = u64::MAX;
        bank.questions[0].source_xml = Some("<question>original &amp; conteúdo</question>".into());
        bank.questions[0].pictures.push(crate::model::Picture {
            name: "foto".into(),
            data: vec![0, 255, 8].into(),
            width_mm: 65.,
            height_mm: 32.5,
        });
        bank.questions[0].import_issues.push("Revisar".into());
        bank.questions[1].category.clear(); // Invalid drafts remain saveable.
        bank.questions[2].category = "/Legado/Subcategoria".into();
        let legacy = dir.join("banco.json");
        crate::model::save_bank(&legacy, &bank).unwrap();
        let bytes = std::fs::read(&legacy).unwrap();
        let (store, reopened) = BankStore::open(&dir).unwrap();
        assert_eq!(reopened.questions, bank.questions);
        assert!(reopened
            .category_labels
            .contains(&"Vazia/Subcategoria".into()));
        assert_eq!(std::fs::read(&legacy).unwrap(), bytes);
        drop(store);
        // Once migrated, the database is authoritative; the preserved JSON is a backup.
        std::fs::write(&legacy, b"old backup").unwrap();
        let (_, again) = BankStore::open(&dir).unwrap();
        assert_eq!(again.questions, bank.questions);
    }
    #[test]
    fn invalid_legacy_is_preserved_and_never_replaced_with_examples() {
        let dir = folder("invalid");
        std::fs::write(dir.join("banco.json"), b"invalid").unwrap();
        assert!(BankStore::open(&dir).is_err());
        assert!(BankStore::open(&dir).is_err());
        assert_eq!(std::fs::read(dir.join("banco.json")).unwrap(), b"invalid");
    }
    #[test]
    fn difficulty_levels_survive_database_reopen_and_json_export() {
        use crate::model::QuestionDifficulty;
        let dir = folder("difficulty");
        let (mut store, mut bank) = BankStore::open(&dir).unwrap();
        let previous = bank.clone();
        let template = bank.questions[0].clone();
        bank.questions = std::iter::once(None)
            .chain(QuestionDifficulty::ALL.into_iter().map(Some))
            .enumerate()
            .map(|(i, difficulty)| {
                let mut question = template.clone();
                question.id = i as u64 + 1;
                question.difficulty = difficulty;
                question
            })
            .collect();
        store.save(&bank, Some(&previous)).unwrap();
        drop(store);
        let (_, reopened) = BankStore::open(&dir).unwrap();
        assert_eq!(reopened.questions, bank.questions);
        let json = dir.join("classified.json");
        crate::model::save_bank(&json, &reopened).unwrap();
        assert_eq!(
            crate::model::read_bank(&json).unwrap().questions,
            bank.questions
        );
        // Existing payloads have no level; loading must not assign one silently.
        let mut legacy = serde_json::to_value(&template).unwrap();
        legacy.as_object_mut().unwrap().remove("difficulty");
        assert_eq!(
            serde_json::from_value::<crate::model::Question>(legacy)
                .unwrap()
                .difficulty,
            None
        );
    }
    #[test]
    fn one_edit_in_ten_thousand_questions_writes_one_payload() {
        let mut store = memory();
        let mut bank = examples();
        let template = bank.questions[0].clone();
        bank.questions = (0..10000)
            .map(|id| {
                let mut q = template.clone();
                q.id = id;
                q
            })
            .collect();
        store.save(&bank, None).unwrap();
        let previous = bank.clone();
        bank.questions[5000].title = "Atualizada".into();
        let before = store.connection.total_changes();
        let start = std::time::Instant::now();
        store.save(&bank, Some(&previous)).unwrap();
        // One payload plus one metadata revision; no whole-table rewrites.
        assert_eq!(store.connection.total_changes() - before, 2);
        println!(
            "10,000 questions: one edit committed in {:?}",
            start.elapsed()
        );
        assert_eq!(store.load().unwrap().questions, bank.questions);
    }
    #[test]
    fn category_move_copy_delete_order_and_transaction_rollback() {
        let mut store = memory();
        let mut bank = examples();
        store.save(&bank, None).unwrap();
        let old = bank.clone();
        bank.category_labels.push("Destino/Sub".into());
        let ids = BTreeSet::from([bank.questions[0].id]);
        crate::model::transfer_questions(&mut bank, &ids, "Destino/Sub", true).unwrap();
        crate::model::transfer_questions(&mut bank, &ids, "Destino/Sub", false).unwrap();
        bank.questions.remove(1);
        bank.questions.reverse();
        store.save(&bank, Some(&old)).unwrap();
        assert_eq!(store.load().unwrap().questions, bank.questions);
        let old = bank.clone();
        bank.questions.remove(0);
        let mut q = old.questions[0].clone();
        q.id = 99;
        bank.questions.push(q);
        store.connection.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON questions WHEN NEW.id='99' BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        assert!(store.save(&bank, Some(&old)).is_err());
        assert_eq!(store.load().unwrap().questions, old.questions);
        let integrity: String = store
            .connection
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        assert_eq!(
            store
                .connection
                .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))
                .unwrap(),
            0
        );
    }
    #[test]
    fn unchanged_save_does_not_write_or_invalidate_another_window() {
        let dir = folder("no-op");
        let (mut first, bank) = BankStore::open(&dir).unwrap();
        let (mut second, mut edited) = BankStore::open(&dir).unwrap();
        let changes = first.connection.total_changes();
        first.save(&bank, Some(&bank)).unwrap();
        assert_eq!(first.connection.total_changes(), changes);
        edited.questions[0].title = "Outra janela".into();
        second.save(&edited, Some(&bank)).unwrap();
        // A stale no-op still reports the conflict rather than hiding it.
        assert!(first.save(&bank, Some(&bank)).unwrap_err().contains("outra janela"));
    }
    #[test]
    fn full_replacement_removes_old_rows_and_preserves_empty_categories() {
        let mut store = memory();
        let mut bank = examples();
        store.save(&bank, None).unwrap();
        bank.questions.truncate(1);
        bank.category_labels = vec!["Nova/Vazia".into()];
        store.save(&bank, None).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.questions, bank.questions);
        assert!(loaded.category_labels.contains(&"Nova/Vazia".into()));
        bank.questions.clear();
        store.save(&bank, None).unwrap();
        assert!(store.load().unwrap().questions.is_empty());
    }
    #[test]
    fn versioned_database_configures_while_another_connection_is_writing() {
        let dir = folder("read-during-write");
        let (mut first, _) = BankStore::open(&dir).unwrap();
        let tx = first.connection.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
        tx.execute("UPDATE bank_meta SET revision=revision+1", []).unwrap();
        let mut reader = BankStore::configure(Connection::open(dir.join("banco.sqlite3")).unwrap()).unwrap();
        assert!(!reader.load().unwrap().questions.is_empty());
        tx.rollback().unwrap();
    }
    #[test]
    fn stale_window_cannot_overwrite_newer_commit() {
        let dir = folder("concurrent");
        let (mut first, old) = BankStore::open(&dir).unwrap();
        let (mut second, mut stale) = BankStore::open(&dir).unwrap();
        let mut newer = old.clone();
        newer.questions[0].title = "Primeira janela".into();
        first.save(&newer, Some(&old)).unwrap();
        stale.questions[0].title = "Janela desatualizada".into();
        assert!(second
            .save(&stale, Some(&old))
            .unwrap_err()
            .contains("outra janela"));
        assert_eq!(second.load().unwrap().questions, newer.questions);
    }
}

impl BankStore {
    pub fn open(directory: &Path) -> Result<(Self, Bank), String> {
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let connection =
            Connection::open(directory.join("banco.sqlite3")).map_err(|e| e.to_string())?;
        let mut store = Self::configure(connection)?;
        let initialized: bool = store
            .connection
            .query_row(
                "SELECT initialized FROM bank_meta WHERE singleton = 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !initialized {
            let legacy = directory.join("banco.json");
            // Never replace an unreadable bank with examples. Keep the legacy file intact.
            let bank = if legacy.exists() {
                read_bank(&legacy)?
            } else {
                examples()
            };
            store.save(&bank, None)?;
        }
        let bank = store.load()?;
        store
            .connection
            .execute_batch("PRAGMA optimize=0x10002;")
            .map_err(|e| e.to_string())?;
        Ok((store, bank))
    }

    fn configure(connection: Connection) -> Result<Self, String> {
        // A second application must fail promptly instead of freezing the UI on a lock.
        connection
            .busy_timeout(Duration::from_millis(150))
            .map_err(|e| e.to_string())?;
        connection
            .execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=256; PRAGMA journal_size_limit=8388608;",
            )
            .map_err(|e| e.to_string())?;
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if version > 1 {
            return Err(
                "Versão do banco mais recente que este aplicativo. Atualize o Test Craft.".into(),
            );
        }
        if version == 0 {
            connection
                .execute_batch(
                    "
                BEGIN IMMEDIATE;
                CREATE TABLE IF NOT EXISTS bank_meta (
                    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                    revision INTEGER NOT NULL, initialized INTEGER NOT NULL CHECK(initialized IN (0,1))
                );
                INSERT OR IGNORE INTO bank_meta VALUES (1,0,0);
                CREATE TABLE IF NOT EXISTS categories (
                    path TEXT PRIMARY KEY,
                    parent TEXT REFERENCES categories(path) DEFERRABLE INITIALLY DEFERRED
                );
                CREATE TABLE IF NOT EXISTS questions (
                    id TEXT PRIMARY KEY, position INTEGER NOT NULL CHECK(position>=0),
                    category TEXT NOT NULL REFERENCES categories(path) DEFERRABLE INITIALLY DEFERRED,
                    payload BLOB NOT NULL
                );
                CREATE INDEX IF NOT EXISTS questions_category_position ON questions(category, position);
                CREATE INDEX IF NOT EXISTS questions_position ON questions(position);
                PRAGMA user_version=1;
                COMMIT;
            ",
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            connection,
            revision: 0,
            read_only: false,
        })
    }

    fn load(&mut self) -> Result<Bank, String> {
        let tx = self.connection.transaction().map_err(|e| e.to_string())?;
        let revision = tx
            .query_row(
                "SELECT revision FROM bank_meta WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let mut questions = Vec::new();
        {
            let mut stmt = tx
                .prepare("SELECT id, category, payload FROM questions ORDER BY position")
                .map_err(|e| e.to_string())?;
            let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
            while let Some(row) = rows.next().map_err(|e| e.to_string())? {
                let id: &str = row.get_ref(0).and_then(|v| Ok(v.as_str()?)).map_err(|e| e.to_string())?;
                let category: &str = row.get_ref(1).and_then(|v| Ok(v.as_str()?)).map_err(|e| e.to_string())?;
                // Deserialize directly from SQLite's row buffer, avoiding a second
                // full allocation/copy of every question and its encoded images.
                let payload = row.get_ref(2).and_then(|v| Ok(v.as_blob()?)).map_err(|e| e.to_string())?;
                let q: Question = serde_json::from_slice(payload).map_err(|e| e.to_string())?;
                if q.id.to_string() != id || q.category != category {
                    return Err(
                        "Banco inconsistente: identificação ou categoria divergente.".into(),
                    );
                }
                questions.push(q);
            }
        }
        let labels = {
            let mut stmt = tx
                .prepare("SELECT path FROM categories WHERE path<>'' ORDER BY path")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        tx.commit().map_err(|e| e.to_string())?;
        self.revision = revision;
        Ok(Bank {
            version: 1,
            questions,
            category_labels: labels,
        })
    }

    /// Commit the complete operation atomically, writing only changed question payloads.
    pub fn save(&mut self, bank: &Bank, previous: Option<&Bank>) -> Result<(), String> {
        if bank.version != 1 || bank.questions.len() > 10000 {
            return Err("Banco incompatível ou com mais de 10.000 questões.".into());
        }
        let ids: BTreeSet<_> = bank.questions.iter().map(|q| q.id).collect();
        if ids.len() != bank.questions.len() {
            return Err("Banco com identificadores repetidos.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let revision: i64 = tx
            .query_row(
                "SELECT revision FROM bank_meta WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if revision != self.revision {
            return Err(
                "O banco foi alterado em outra janela. Reabra o aplicativo antes de salvar.".into(),
            );
        }
        // Check the revision even for a no-op, but avoid writes and WAL growth.
        if previous.is_some_and(|old| {
            old.version == bank.version
                && old.questions == bank.questions
                && old.category_labels == bank.category_labels
        }) {
            return tx.commit().map_err(|e| e.to_string());
        }
        let old: BTreeMap<_, _> = previous
            .into_iter()
            .flat_map(|b| b.questions.iter().enumerate())
            .map(|(i, q)| (q.id, (i, q)))
            .collect();
        let old_labels: Option<BTreeSet<String>> = previous.map(|bank| {
            categories(bank)
                .into_iter()
                .chain(bank.questions.iter().map(|q| q.category.clone()))
                .collect()
        });
        let mut labels: BTreeSet<_> = categories(bank).into_iter().collect();
        labels.extend(bank.questions.iter().map(|q| q.category.clone()));
        {
            let mut insert = tx
                .prepare_cached("INSERT OR IGNORE INTO categories(path,parent) VALUES (?1,?2)")
                .map_err(|e| e.to_string())?;
            for path in labels
                .iter()
                .filter(|p| old_labels.as_ref().is_none_or(|old| !old.contains(*p)))
            {
                let parent = path
                    .rsplit_once('/')
                    .map(|(p, _)| p)
                    .filter(|p| !p.is_empty());
                insert
                    .execute(params![path, parent])
                    .map_err(|e| e.to_string())?;
            }
        }
        // Without a previous snapshot this is a full replacement, not an upsert.
        let removed: Vec<String> = if previous.is_some() {
            old.keys().filter(|id| !ids.contains(id)).map(u64::to_string).collect()
        } else {
            let mut stmt = tx.prepare_cached("SELECT id FROM questions").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            let existing = rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
            existing.into_iter().filter(|id| id.parse::<u64>().map_or(true, |id| !ids.contains(&id))).collect()
        };
        {
            let mut delete = tx.prepare_cached("DELETE FROM questions WHERE id=?1").map_err(|e| e.to_string())?;
            for id in removed {
                delete.execute([id]).map_err(|e| e.to_string())?;
            }
        }
        {
            let mut upsert = tx.prepare_cached("INSERT INTO questions(id,position,category,payload) VALUES (?1,?2,?3,?4)
                ON CONFLICT(id) DO UPDATE SET position=excluded.position,category=excluded.category,payload=excluded.payload").map_err(|e| e.to_string())?;
            let mut position = tx
                .prepare_cached("UPDATE questions SET position=?2 WHERE id=?1")
                .map_err(|e| e.to_string())?;
            for (i, q) in bank.questions.iter().enumerate() {
                match old.get(&q.id) {
                    Some((old_i, old_q)) if *old_q == q => {
                        if *old_i != i {
                            position
                                .execute(params![q.id.to_string(), i as i64])
                                .map_err(|e| e.to_string())?;
                        }
                    }
                    _ => {
                        let payload = serde_json::to_vec(q).map_err(|e| e.to_string())?;
                        upsert
                            .execute(params![q.id.to_string(), i as i64, q.category, payload])
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        let existing = if let Some(old) = old_labels {
            old.into_iter().collect::<Vec<_>>()
        } else {
            let mut stmt = tx
                .prepare("SELECT path FROM categories")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        {
            let mut delete = tx.prepare_cached("DELETE FROM categories WHERE path=?1").map_err(|e| e.to_string())?;
            for path in existing.iter().filter(|p| !labels.contains(*p)) {
                delete.execute([path]).map_err(|e| e.to_string())?;
            }
        }
        tx.execute(
            "UPDATE bank_meta SET revision=revision+1, initialized=1 WHERE singleton=1",
            [],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        self.revision += 1;
        Ok(())
    }
}

impl Drop for BankStore {
    fn drop(&mut self) {
        if self.read_only { return; }
        let _ = self
            .connection
            .execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(PASSIVE);");
    }
}
