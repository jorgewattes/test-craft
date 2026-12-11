//! Local MCP tools. The bank is read-only; generation and PDF export use the UI engine.
mod protocol;
#[cfg(test)]
mod tests;

use crate::{export_history, model::*, pdf, storage::BankReader};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{hash_map::RandomState, BTreeMap, BTreeSet},
    hash::BuildHasher,
    path::PathBuf,
    time::{Duration, Instant},
};

pub use protocol::serve;
pub const INSTRUCTIONS: &str = include_str!("../../mcp/orientacoes.txt");
pub const TOOLS: &str = include_str!("../../mcp/tools.json");
const MAX_DRAFTS: usize = 4;
const TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Clone)]
pub struct Config {
    pub data_dir: Option<PathBuf>,
    pub output_dir: PathBuf,
}

struct Draft {
    batch: Batch,
    created: Instant,
    request_key: String,
    revision: i64,
    exported: Option<PathBuf>,
}

pub struct Server {
    config: Config,
    reader: Option<BankReader>,
    bank: Bank,
    revision: i64,
    positions: BTreeMap<u64, usize>,
    search: Vec<String>,
    validation: BTreeMap<u64, Result<String, String>>,
    drafts: BTreeMap<String, Draft>,
    legacy_version: Option<String>,
    initialized: bool,
}

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            _ => c,
        })
        .collect()
}
fn clip(s: &str, limit: usize) -> String {
    s.chars().take(limit).collect()
}
fn decode<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("Argumentos inválidos: {e}"))
}
fn page(limit: usize) -> Result<(), String> {
    if (1..=50).contains(&limit) {
        Ok(())
    } else {
        Err("limit deve estar entre 1 e 50.".into())
    }
}
fn default_limit() -> usize {
    10
}
fn default_seed() -> u64 {
    2026
}

pub fn client_config(
    command: &std::path::Path,
    data: Option<&std::path::Path>,
    output: &std::path::Path,
) -> Value {
    let mut args = vec![
        "--output-dir".to_owned(),
        output.to_string_lossy().into_owned(),
    ];
    if let Some(data) = data {
        args.extend(["--data-dir".into(), data.to_string_lossy().into_owned()]);
    } else {
        args.push("--demo".into());
    }
    json!({"mcpServers":{"test-craft":{"command":command,"args":args}}})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Search {
    query: String,
    category: String,
    difficulty: Option<QuestionDifficulty>,
    status: String,
    offset: usize,
    #[serde(default = "default_limit")]
    limit: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuestionId {
    id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftId {
    draft_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    draft_id: String,
    #[serde(default)]
    student_index: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    include_key: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reorder {
    draft_id: String,
    order: Vec<usize>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pool {
    category: String,
    count: usize,
    #[serde(default)]
    difficulty: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewAnswer {
    text: String,
    correct: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewVariable {
    name: String,
    min: f64,
    max: f64,
    decimals: u32,
    #[serde(default)]
    values: Vec<f64>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewQuestion {
    title: String,
    category: String,
    text: String,
    #[serde(default)]
    difficulty: Option<QuestionDifficulty>,
    #[serde(default)]
    variables: Vec<NewVariable>,
    answers: Vec<NewAnswer>,
}
impl NewQuestion {
    fn question(&self, id: u64) -> Result<Question, String> {
        if !(2..=8).contains(&self.answers.len())
            || self.text.len() > 20000
            || self.title.len() > 500
            || self.category.len() > 100
            || self.answers.iter().any(|a| a.text.len() > 10000)
            || self.variables.len() > 12
            || self.variables.iter().any(|v| v.values.len() > 10000)
        {
            return Err(
                "Questão excede os limites de texto, categoria ou variáveis; consulte MCP.md."
                    .into(),
            );
        }
        Ok(Question {
            id,
            title: self.title.clone(),
            category: self.category.clone(),
            text: self.text.clone(),
            difficulty: self.difficulty,
            status: QuestionStatus::Ready,
            variables: self
                .variables
                .iter()
                .map(|v| Variable {
                    name: v.name.clone(),
                    min: v.min,
                    max: v.max,
                    decimals: v.decimals,
                    values: v.values.clone(),
                })
                .collect(),
            answers: self
                .answers
                .iter()
                .map(|a| Answer {
                    text: a.text.clone(),
                    correct: a.correct,
                    pictures: vec![],
                })
                .collect(),
            pictures: vec![],
            import_issues: vec![],
            source_xml: None,
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExamSpec {
    title: String,
    students: Vec<String>,
    #[serde(default)]
    institution: String,
    #[serde(default)]
    teacher: String,
    #[serde(default)]
    class_name: String,
    #[serde(default)]
    date: String,
    #[serde(default = "default_seed")]
    seed: u64,
    #[serde(default)]
    same_questions: bool,
    #[serde(default)]
    pools: Vec<Pool>,
    #[serde(default)]
    question_ids: Vec<String>,
    #[serde(default)]
    questions: Vec<NewQuestion>,
}

impl Server {
    pub fn new(config: Config) -> Self {
        let demo = config.data_dir.is_none();
        let mut server = Self {
            config,
            reader: None,
            bank: if demo {
                examples()
            } else {
                Bank {
                    version: 1,
                    questions: vec![],
                    category_labels: vec![],
                }
            },
            revision: if demo { 0 } else { -1 },
            positions: BTreeMap::new(),
            search: vec![],
            validation: BTreeMap::new(),
            drafts: BTreeMap::new(),
            legacy_version: None,
            initialized: false,
        };
        server.index();
        server
    }
    fn index(&mut self) {
        self.positions = self
            .bank
            .questions
            .iter()
            .enumerate()
            .map(|(i, q)| (q.id, i))
            .collect();
        self.search = self
            .bank
            .questions
            .iter()
            .map(|q| normalize(&format!("{} {} {}", q.title, q.category, q.text)))
            .collect();
        self.validation.clear();
    }
    fn sync(&mut self) -> Result<(), String> {
        if let Some(path) = &self.config.data_dir {
            if self.reader.is_none() {
                self.reader = Some(BankReader::open(path)?);
            }
            if let Some((bank, revision)) = self.reader.as_mut().unwrap().refresh()? {
                let next: BTreeMap<_, _> = bank
                    .questions
                    .iter()
                    .enumerate()
                    .map(|(i, q)| (q.id, i))
                    .collect();
                let mut preserved = std::mem::take(&mut self.validation);
                preserved.retain(|id, _| {
                    self.positions
                        .get(id)
                        .zip(next.get(id))
                        .is_some_and(|(&old, &new)| self.bank.questions[old] == bank.questions[new])
                });
                self.bank = bank;
                self.revision = revision;
                self.index();
                self.validation = preserved;
            }
        }
        Ok(())
    }
    fn expire(&mut self) {
        self.drafts.retain(|_, d| d.created.elapsed() < TTL);
    }
    fn question_summary(&self, q: &Question) -> Value {
        json!({"id":q.id.to_string(),"title":clip(&q.title,160),"category":q.category,
            "status":q.status,"difficulty":q.difficulty,"excerpt":clip(&q.text,200),
            "validation":self.validation.get(&q.id).map(|r|json!({"valid":r.is_ok(),"error":r.as_ref().err()}))})
    }
    fn picture_summary(p: &Picture) -> Value {
        json!({"name":p.name,"bytes":p.data.len(),"width_mm":p.width_mm,"height_mm":p.height_mm})
    }
    fn instance_view(q: &Instance, key: bool) -> Value {
        let answers: Vec<_> = q
            .answers
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let mut value = json!({"label":answer_label(i),"text":a.text,
                "pictures":a.pictures.iter().map(Self::picture_summary).collect::<Vec<_>>()});
                if key {
                    value["correct"] = json!(a.correct);
                }
                value
            })
            .collect();
        let mut value = json!({"title":q.title,"category":q.category,"text":q.text,"values":q.values,
            "pictures":q.pictures.iter().map(Self::picture_summary).collect::<Vec<_>>(),"answers":answers});
        if key {
            value["answer_key"] = json!(pdf::letters(q));
        }
        value
    }
    fn draft_summary(id: &str, d: &Draft) -> Value {
        json!({"draft_id":id,"title":d.batch.title,"students":d.batch.students.len(),
            "questions_per_student":d.batch.students[0].questions.len(),"seed":d.batch.seed,
            "same_questions":d.batch.same_questions,"bank_revision":d.revision.to_string(),
            "expires_in_seconds":TTL.saturating_sub(d.created.elapsed()).as_secs(),"exported_folder":d.exported})
    }
    fn prepare(&mut self, spec: ExamSpec) -> Result<Value, String> {
        if (!spec.pools.is_empty() && !spec.question_ids.is_empty())
            || spec.pools.len() > 100
            || spec.questions.len() > 100
            || spec.question_ids.len() > 100
        {
            return Err("Use pools OU question_ids, com até 100 seleções; questions pode acrescentar até 100 questões novas.".into());
        }
        if spec.students.is_empty()
            || spec.students.len() > 1000
            || spec
                .students
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 200 || s.chars().any(char::is_control))
        {
            return Err(
                "Informe de 1 a 1.000 nomes, sem linhas vazias ou caracteres de controle.".into(),
            );
        }
        if [
            &spec.title,
            &spec.institution,
            &spec.teacher,
            &spec.class_name,
            &spec.date,
        ]
        .iter()
        .any(|s| s.len() > 1000)
        {
            return Err("Os campos do cabeçalho devem ter até 1.000 bytes.".into());
        }
        if !spec.pools.is_empty() || !spec.question_ids.is_empty() {
            self.sync()?;
        }
        let request_key = serde_json::to_string(&spec).map_err(|e| e.to_string())?;
        if let Some((id, d)) = self
            .drafts
            .iter()
            .find(|(_, d)| d.revision == self.revision && d.request_key == request_key)
        {
            return Ok(Self::draft_summary(id, d));
        }
        if self.drafts.len() >= MAX_DRAFTS {
            return Err("Há 4 prévias abertas. Use exam_discard antes de criar outra.".into());
        }
        let ids: BTreeSet<u64> = spec
            .question_ids
            .iter()
            .map(|id| {
                id.parse::<u64>()
                    .map_err(|_| "IDs devem ser strings decimais.".to_owned())
            })
            .collect::<Result<_, _>>()?;
        if ids.len() != spec.question_ids.len() {
            return Err("Há IDs repetidos na seleção.".into());
        }
        for id in &ids {
            let position = self
                .positions
                .get(id)
                .ok_or_else(|| format!("Questão {id} não existe no banco atual."))?;
            let q = &self.bank.questions[*position];
            if q.status != QuestionStatus::Ready {
                return Err(format!("Questão {id} está em rascunho."));
            }
            validate(q).map_err(|e| format!("Questão {id}: {e}"))?;
        }
        let mut working = Bank {
            version: 1,
            category_labels: vec![],
            questions: self
                .bank
                .questions
                .iter()
                .filter(|q| {
                    ids.contains(&q.id) || spec.pools.iter().any(|p| p.category == q.category)
                })
                .cloned()
                .collect(),
        };
        let mut plan = Vec::new();
        for pool in &spec.pools {
            if pool.count == 0 || pool.count > 100 {
                return Err("Cada quantidade deve estar entre 1 e 100.".into());
            }
            let key = match pool.difficulty.as_deref() {
                None | Some("all") => pool.category.clone(),
                Some("unclassified") => proof_pool_key(&pool.category, None),
                Some(level) => proof_pool_key(
                    &pool.category,
                    Some(
                        serde_json::from_value(json!(level))
                            .map_err(|_| "Classificação desconhecida.".to_owned())?,
                    ),
                ),
            };
            plan.push((key, pool.count));
        }
        if !ids.is_empty() {
            let mut counts = BTreeMap::new();
            for q in &working.questions {
                *counts.entry(q.category.clone()).or_insert(0) += 1;
            }
            plan.extend(counts);
        }
        let id = format!(
            "{:016x}{:016x}",
            RandomState::new().hash_one(&request_key),
            RandomState::new().hash_one(self.drafts.len())
        );
        let mut restore_categories = BTreeMap::new();
        for (i, new) in spec.questions.iter().enumerate() {
            // A separate temporary pool guarantees authored questions are all
            // included, even when their real category also appears in a quota.
            let virtual_category = format!("MCP_{id}_{i}");
            let mut q = new.question(0)?;
            validate(&q).map_err(|e| format!("{}: {e}", q.title))?;
            let mut next_id = 0u64;
            while working.questions.iter().any(|q| q.id == next_id) {
                next_id = next_id
                    .checked_add(1)
                    .ok_or("Não há identificadores disponíveis.")?;
            }
            q.id = next_id;
            restore_categories.insert(virtual_category.clone(), q.category.clone());
            q.category = virtual_category.clone();
            plan.push((virtual_category, 1));
            working.questions.push(q);
        }
        let count: usize = plan.iter().map(|(_, n)| n).sum();
        if count == 0 || count > 100 || count.saturating_mul(spec.students.len()) > 10000 {
            return Err("Use 1–100 questões por aluno e até 10.000 instâncias por pedido.".into());
        }
        let mut batch = generate_with_mode(
            &working,
            &plan,
            &spec.students.join("\n"),
            spec.seed,
            &spec.title,
            &spec.institution,
            &spec.teacher,
            &spec.date,
            &spec.class_name,
            spec.same_questions,
        )?;
        for student in &mut batch.students {
            for q in &mut student.questions {
                if let Some(category) = restore_categories.get(&q.category) {
                    q.category = category.clone();
                }
            }
        }
        for (category, _) in &mut batch.plan {
            if let Some(real) = restore_categories.get(category) {
                *category = real.clone();
            }
        }
        let draft = Draft {
            batch,
            created: Instant::now(),
            request_key,
            revision: self.revision,
            exported: None,
        };
        let result = Self::draft_summary(&id, &draft);
        self.drafts.insert(id, draft);
        Ok(result)
    }
    fn tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        self.expire();
        match name {
            "bank_status" => {
                let _: Empty = decode(args)?;
                self.sync()?;
                Ok(
                    json!({"version":env!("CARGO_PKG_VERSION"),"bank_revision":self.revision.to_string(),
                    "questions":self.bank.questions.len(),"data_dir":self.config.data_dir,"output_dir":self.config.output_dir,
                    "bank_read_only":true,"demo":self.config.data_dir.is_none(),"max_drafts":MAX_DRAFTS,"draft_lifetime_seconds":TTL.as_secs()}),
                )
            }
            "category_list" | "question_search" => {
                if name == "category_list"
                    && args.as_object().is_some_and(|o| {
                        o.keys()
                            .any(|k| !["query", "offset", "limit"].contains(&k.as_str()))
                    })
                {
                    return Err("category_list aceita somente query, offset e limit.".into());
                }
                let search: Search = decode(args)?;
                page(search.limit)?;
                if !["", "all", "ready", "draft", "error"].contains(&search.status.as_str()) {
                    return Err("status deve ser all, ready, draft ou error.".into());
                }
                self.sync()?;
                let query = normalize(&search.query);
                if name == "category_list" {
                    let mut rows = BTreeMap::<String, (usize, usize)>::new();
                    for cat in categories(&self.bank) {
                        rows.entry(cat).or_default();
                    }
                    for q in &self.bank.questions {
                        let row = rows.entry(q.category.clone()).or_default();
                        row.0 += 1;
                        if q.status == QuestionStatus::Ready {
                            row.1 += 1;
                        }
                    }
                    let rows: Vec<_>=rows.into_iter().filter(|(cat,_)| normalize(cat).contains(&query))
                        .map(|(category,(total,ready))|json!({"category":category,"total":total,"ready_before_validation":ready,"includes_descendants":false})).collect();
                    return Ok(
                        json!({"bank_revision":self.revision.to_string(),"total":rows.len(),"offset":search.offset,
                        "items":rows.iter().skip(search.offset).take(search.limit).collect::<Vec<_>>(),
                        "next_offset":if search.offset.saturating_add(search.limit)<rows.len(){Some(search.offset+search.limit)}else{None}}),
                    );
                }
                let mut found = Vec::new();
                for (i, q) in self.bank.questions.iter().enumerate() {
                    if !self.search[i].contains(&query)
                        || (!search.category.is_empty()
                            && !category_matches(&q.category, &search.category))
                        || search.difficulty.is_some_and(|d| q.difficulty != Some(d))
                    {
                        continue;
                    }
                    let valid = match search.status.as_str() {
                        "ready" | "error" => {
                            let result = self.validation.entry(q.id).or_insert_with(|| validate(q));
                            if search.status == "ready" {
                                q.status == QuestionStatus::Ready && result.is_ok()
                            } else {
                                result.is_err()
                            }
                        }
                        "draft" => q.status == QuestionStatus::Draft,
                        _ => true,
                    };
                    if valid {
                        found.push(i);
                    }
                }
                Ok(
                    json!({"bank_revision":self.revision.to_string(),"total":found.len(),"offset":search.offset,
                    "items":found.iter().skip(search.offset).take(search.limit).map(|&i|self.question_summary(&self.bank.questions[i])).collect::<Vec<_>>(),
                    "next_offset":if search.offset.saturating_add(search.limit)<found.len(){Some(search.offset+search.limit)}else{None}}),
                )
            }
            "question_get" => {
                let args: QuestionId = decode(args)?;
                self.sync()?;
                let id = args.id.parse::<u64>().map_err(|_| "ID inválido.")?;
                let q = &self.bank.questions
                    [*self.positions.get(&id).ok_or("Questão não encontrada.")?];
                let validation = self.validation.entry(id).or_insert_with(|| validate(q));
                Ok(
                    json!({"id":q.id.to_string(),"title":q.title,"category":q.category,"status":q.status,"difficulty":q.difficulty,
                    "text":q.text,"validation":{"valid":validation.is_ok(),"error":validation.as_ref().err()},
                    "variables":q.variables.iter().map(|v|json!({"name":v.name,"min":v.min,"max":v.max,"decimals":v.decimals,
                        "dataset_count":v.values.len(),"values_preview":v.values.iter().take(20).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                    "answers":q.answers.iter().enumerate().map(|(i,a)|json!({"label":answer_label(i),"text":a.text,"correct":a.correct,
                        "pictures":a.pictures.iter().map(Self::picture_summary).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                    "pictures":q.pictures.iter().map(Self::picture_summary).collect::<Vec<_>>()}),
                )
            }
            "question_validate" => {
                let args: NewQuestion = decode(args)?;
                let q = args.question(0)?;
                validate(&q)?;
                Ok(
                    json!({"valid":true,"preview":Self::instance_view(&review_preview(&q,2026)?,true)}),
                )
            }
            "exam_prepare" => self.prepare(decode(args)?),
            "exam_preview" => {
                let args: Preview = decode(args)?;
                page(args.limit)?;
                let draft = self
                    .drafts
                    .get(&args.draft_id)
                    .ok_or("Prévia ausente/expirada. Use exam_prepare novamente.")?;
                let student = draft
                    .batch
                    .students
                    .get(args.student_index)
                    .ok_or("student_index fora do lote.")?;
                Ok(
                    json!({"draft_id":args.draft_id,"student_index":args.student_index,"student":student.name,
                    "total":student.questions.len(),"offset":args.offset,
                    "questions":student.questions.iter().skip(args.offset).take(args.limit).map(|q|Self::instance_view(q,args.include_key)).collect::<Vec<_>>()}),
                )
            }
            "exam_reorder" => {
                let args: Reorder = decode(args)?;
                let draft = self
                    .drafts
                    .get_mut(&args.draft_id)
                    .ok_or("Prévia ausente/expirada.")?;
                let count = draft.batch.students[0].questions.len();
                if draft.exported.is_some() {
                    return Err(
                        "A prova já foi exportada. Prepare outra prévia para alterar sua ordem."
                            .into(),
                    );
                }
                if args.order.len() != count
                    || args.order.iter().copied().collect::<BTreeSet<_>>() != (0..count).collect()
                {
                    return Err(
                        "order deve conter todos os índices, começando em 0, sem repetições."
                            .into(),
                    );
                }
                let previous = if draft.batch.question_order.len() == count {
                    draft.batch.question_order.clone()
                } else {
                    (0..count).collect()
                };
                draft.batch.apply_question_order(&args.order);
                draft.batch.question_order = args.order.iter().map(|&i| previous[i]).collect();
                draft.request_key.clear();
                Ok(Self::draft_summary(&args.draft_id, draft))
            }
            "exam_export" => {
                let args: DraftId = decode(args)?;
                let draft = self
                    .drafts
                    .get_mut(&args.draft_id)
                    .ok_or("Prévia ausente/expirada.")?;
                if draft.exported.is_none() {
                    let root = self.config.output_dir.join(&args.draft_id);
                    let folder = pdf::export(&draft.batch, &root)?;
                    // Record immediately so a retry after a history-write failure
                    // retries that write, instead of creating another set of PDFs.
                    draft.exported = Some(folder);
                }
                let folder = draft.exported.as_ref().unwrap();
                let history = if let Some(data) = &self.config.data_dir {
                    export_history::save(data, folder, &draft.batch)?;
                    true
                } else {
                    let path = folder.join("lote.json");
                    if !path.exists() {
                        std::fs::write(
                            &path,
                            serde_json::to_vec(&draft.batch).map_err(|e| e.to_string())?,
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    false
                };
                Ok(
                    json!({"draft_id":args.draft_id,"folder":folder,"exam_pdf":folder.join("todas_as_provas.pdf"),
                    "answer_key_pdf":folder.join("gabarito_consolidado.pdf"),"history_saved":history,
                    "open_in_app":if history {"Arquivos locais → Atualizar → abrir prévia"} else {"test-craft.exe --open-batch <folder>/lote.json"}}),
                )
            }
            "exam_discard" => {
                let args: DraftId = decode(args)?;
                Ok(json!({"discarded":self.drafts.remove(&args.draft_id).is_some()}))
            }
            _ => Err("Ferramenta desconhecida.".into()),
        }
    }
}
