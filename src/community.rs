//! Repository catalog. Files are data only; never execute contributed content.
use crate::model::{Bank, Question, QuestionStatus};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

const MAX_BYTES: usize = 20_000_000;
const MAX_FILE_BYTES: usize = 2_000_000;
include!(concat!(env!("OUT_DIR"), "/community_files.rs"));

#[derive(Deserialize)]
struct Index {
    version: u32,
    files: Vec<String>,
}

pub struct Entry {
    pub question: Question,
    pub file: String,
    pub validation_error: Option<String>,
}
pub struct Catalog {
    pub entries: Vec<Entry>,
    pub source: String,
}

/// Ignore local identifiers and destination categories when recognizing a copy.
pub fn question_key(q: &Question) -> String {
    let mut q = q.clone();
    q.id = 0;
    q.category.clear();
    serde_json::to_string(&q).expect("serializable question")
}

fn safe_path(path: &str) -> bool {
    path.ends_with(".json")
        && path != "index.json"
        && path.split('/').count() >= 3
        && path.split('/').all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && p.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
                })
        })
}

fn load(
    mut fetch: impl FnMut(&str) -> Result<Vec<u8>, String>,
    source: String,
) -> Result<Catalog, String> {
    let bytes = fetch("index.json")?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err("Índice maior que 2 MB.".into());
    }
    let index: Index =
        serde_json::from_slice(&bytes).map_err(|e| format!("Índice inválido: {e}"))?;
    if index.version != 1 || index.files.is_empty() || index.files.len() > 100 {
        return Err("O índice precisa ter versão 1 e de 1 a 100 arquivos.".into());
    }
    let mut paths = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let mut entries = Vec::new();
    let mut total = bytes.len();
    for file in index.files {
        if !safe_path(&file) || !paths.insert(file.clone()) {
            return Err(format!("Caminho inválido ou repetido no índice: {file}"));
        }
        let bytes = fetch(&file).map_err(|e| format!("{file}: {e}"))?;
        total += bytes.len();
        if bytes.len() > MAX_FILE_BYTES || total > MAX_BYTES {
            return Err("Catálogo excede 2 MB por arquivo ou 20 MB no total.".into());
        }
        let bank: Bank =
            serde_json::from_slice(&bytes).map_err(|e| format!("{file}: JSON inválido: {e}"))?;
        if bank.version != 1 || bank.questions.is_empty() {
            return Err(format!("{file}: use versão 1 e inclua questões."));
        }
        let mut ids = BTreeSet::new();
        for mut q in bank.questions {
            if !ids.insert(q.id) {
                return Err(format!("{file}: identificador repetido."));
            }
            if q.category.split('/').count() < 2
                || q.category.split('/').any(|s| s.trim().is_empty())
            {
                return Err(format!("{file}: informe Assunto/Subtópico na categoria."));
            }
            if q.status != QuestionStatus::Ready {
                return Err(format!(
                    "{file}: '{}' deve estar pronta para compartilhar.",
                    q.title
                ));
            }
            let validation_error = crate::model::validate(&q).err();
            if keys.insert(question_key(&q)) {
                q.id = entries.len() as u64 + 1;
                entries.push(Entry {
                    question: q,
                    file: file.clone(),
                    validation_error,
                });
                if entries.len() > 10000 {
                    return Err("Catálogo com mais de 10.000 questões.".into());
                }
            }
        }
    }
    Ok(Catalog { entries, source })
}

pub fn bundled() -> Result<Catalog, String> {
    load(
        |path| {
            BUNDLED_FILES
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, s)| s.as_bytes().to_vec())
                .ok_or_else(|| format!("Arquivo ausente: {path}"))
        },
        "Cópia incluída nesta versão (sem internet)".into(),
    )
}
pub fn local(folder: &Path) -> Result<Catalog, String> {
    let root = folder.canonicalize().map_err(|e| e.to_string())?;
    load(
        |path| {
            let file = root.join(path).canonicalize().map_err(|e| e.to_string())?;
            if !file.starts_with(&root) {
                return Err("Arquivo fora da pasta de questões.".into());
            }
            let metadata = std::fs::metadata(&file).map_err(|e| e.to_string())?;
            if metadata.len() > MAX_FILE_BYTES as u64 {
                return Err("Arquivo maior que 2 MB.".into());
            }
            std::fs::read(file).map_err(|e| e.to_string())
        },
        format!("Pasta local: {}", root.display()),
    )
}
pub fn remote(repo: &str, cancelled: Arc<AtomicBool>) -> Result<Catalog, String> {
    let repo = crate::updater::repository(repo)?;
    let start = Instant::now();
    load(
        |path| {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Consulta cancelada.".into());
            }
            let remaining = 60u64.saturating_sub(start.elapsed().as_secs());
            if remaining == 0 {
                return Err("A consulta excedeu 60 segundos. Tente novamente.".into());
            }
            let url = format!("https://raw.githubusercontent.com/{repo}/main/questoes/{path}");
            let output = crate::updater::hidden_command(crate::updater::curl_path().as_os_str())
                .args([
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--tlsv1.2",
                    "--connect-timeout",
                    "10",
                    "--max-time",
                    &remaining.min(15).to_string(),
                    "--max-filesize",
                    "2000000",
                    "--write-out",
                    "\n%{http_code}",
                    "--url",
                    &url,
                ])
                .output()
                .map_err(|e| format!("Não foi possível consultar o repositório: {e}"))?;
            if !output.status.success() {
                let response = String::from_utf8_lossy(&output.stdout);
                let status = response.lines().last().unwrap_or("000");
                return Err(match status {
                    "404" => format!("Catálogo não encontrado em {repo}/main/questoes/{path}. Confira se a pasta foi publicada."),
                    "403" | "429" => "O GitHub limitou as consultas. Aguarde e tente atualizar novamente.".into(),
                    _ => "Falha na conexão com o GitHub. Tente novamente ou use a cópia incluída.".into(),
                });
            }
            let mut bytes = output.stdout;
            if let Some(end) = bytes.iter().rposition(|b| *b == b'\n') {
                bytes.truncate(end);
            }
            Ok(bytes)
        },
        format!("GitHub: {repo} · branch main"),
    )
}

pub fn selected(
    catalog: &Catalog,
    checked: &BTreeSet<u64>,
    existing: &Bank,
) -> Result<Bank, String> {
    let mut keys: BTreeSet<_> = existing.questions.iter().map(question_key).collect();
    let questions: Vec<_> = catalog
        .entries
        .iter()
        .filter(|e| checked.contains(&e.question.id))
        .filter(|e| keys.insert(question_key(&e.question)))
        .map(|e| e.question.clone())
        .collect();
    if questions.is_empty() {
        return Err("Selecione questões novas para importar.".into());
    }
    if existing.questions.len() + questions.len() > 10000 {
        return Err("A seleção excederia o limite local de 10.000 questões.".into());
    }
    Ok(Bank {
        version: 1,
        questions,
        category_labels: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_catalog_is_valid_and_matches_repository_files() {
        let a = bundled().unwrap();
        let b = local(&Path::new(env!("CARGO_MANIFEST_DIR")).join("questoes")).unwrap();
        assert!(a.entries.len() >= 6);
        assert_eq!(
            a.entries.iter().map(|e| &e.question).collect::<Vec<_>>(),
            b.entries.iter().map(|e| &e.question).collect::<Vec<_>>()
        );
        assert!(a
            .entries
            .iter()
            .all(|e| e.validation_error == crate::model::validate(&e.question).err()));
    }
    #[test]
    fn selection_preserves_hierarchy_avoids_duplicates_and_persists() {
        let catalog = bundled().unwrap();
        let checked = [1, 3].into_iter().collect();
        let mut existing = Bank {
            version: 1,
            questions: vec![],
            category_labels: vec![],
        };
        let selected = selected(&catalog, &checked, &existing).unwrap();
        let categories: Vec<_> = selected
            .questions
            .iter()
            .map(|q| q.category.clone())
            .collect();
        crate::model::merge_import(&mut existing, selected, &BTreeSet::new(), true).unwrap();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("checks/community-bank");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("selection.json");
        crate::model::save_bank(&file, &existing).unwrap();
        let json = crate::model::read_bank(&file).unwrap();
        assert_eq!(json.questions, existing.questions);
        let database = folder.join(format!("sqlite-{}-{}", std::process::id(), crate::now()));
        let (mut store, previous) = crate::storage::BankStore::open(&database).unwrap();
        store.save(&existing, Some(&previous)).unwrap();
        drop(store);
        let (_, mut reopened) = crate::storage::BankStore::open(&database).unwrap();
        assert_eq!(reopened.questions, existing.questions);
        assert_eq!(
            reopened
                .questions
                .iter()
                .map(|q| q.category.clone())
                .collect::<Vec<_>>(),
            categories
        );
        reopened.questions[0].category = "Movida/Subtópico".into();
        assert!(super::selected(&catalog, &checked, &reopened).is_err());
        let all = catalog.entries.iter().map(|e| e.question.id).collect();
        assert_eq!(
            super::selected(&catalog, &all, &reopened)
                .unwrap()
                .questions
                .len(),
            catalog.entries.len() - 2
        );
        reopened.questions = vec![reopened.questions[0].clone(); 9999];
        assert!(super::selected(&catalog, &all, &reopened).is_err());
    }
    #[test]
    fn local_questions_keep_all_content_and_report_review_issues() {
        let catalog = bundled().unwrap();
        assert_eq!(catalog.entries.len(), 56);
        let local: Vec<_> = catalog
            .entries
            .iter()
            .filter(|e| e.file.ends_with("banco-local.json"))
            .collect();
        assert_eq!(local.len(), 50);
        assert_eq!(
            local
                .iter()
                .map(|e| e.question.pictures.len()
                    + e.question
                        .answers
                        .iter()
                        .map(|a| a.pictures.len())
                        .sum::<usize>())
                .sum::<usize>(),
            18
        );
        let invalid = local.iter().find(|e| e.validation_error.is_some()).unwrap();
        let selected = selected(
            &catalog,
            &BTreeSet::from([invalid.question.id]),
            &Bank {
                version: 1,
                questions: vec![],
                category_labels: vec![],
            },
        )
        .unwrap();
        assert_eq!(selected.questions[0], invalid.question);
        let errors = BTreeSet::from([invalid.question.id]);
        let mut bank = Bank {
            version: 1,
            questions: vec![],
            category_labels: vec![],
        };
        crate::model::merge_import(&mut bank, selected, &errors, false).unwrap();
        assert!(
            bank.questions.is_empty(),
            "Review issues are excluded unless explicitly included"
        );
    }
    #[test]
    fn rejects_unsafe_duplicate_missing_or_unsupported_catalogs() {
        for file in [
            "../escape.json",
            "/absolute/a.json",
            "a/../b.json",
            "a/b/evil%2f.json",
            "a/b/x.JSON",
        ] {
            let index = serde_json::json!({"version":1,"files":[file]}).to_string();
            assert!(load(
                |p| if p == "index.json" {
                    Ok(index.as_bytes().to_vec())
                } else {
                    panic!("unsafe path fetched")
                },
                String::new()
            )
            .is_err());
        }
        assert!(load(
            |_| Ok(br#"{"version":2,"files":["a/b/c.json"]}"#.to_vec()),
            String::new()
        )
        .is_err());
        let index = br#"{"version":1,"files":["a/b/c.json"]}"#;
        assert!(load(
            |p| if p == "index.json" {
                Ok(index.to_vec())
            } else {
                Err("ausente".into())
            },
            String::new()
        )
        .is_err());
        let dup = br#"{"version":1,"files":["a/b/c.json","a/b/c.json"]}"#;
        let sample = BUNDLED_FILES
            .iter()
            .find(|(p, _)| *p != "index.json")
            .unwrap()
            .1;
        assert!(load(
            |p| Ok(if p == "index.json" {
                dup.to_vec()
            } else {
                sample.as_bytes().to_vec()
            }),
            String::new()
        )
        .is_err());
    }
}
