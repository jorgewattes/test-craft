use super::*;
use std::{
    io::Cursor,
    sync::atomic::{AtomicU64, Ordering},
};

fn folder() -> PathBuf {
    static ID: AtomicU64 = AtomicU64::new(0);
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("checks")
        .join(format!(
            "mcp-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ))
}
fn demo() -> Server {
    Server::new(Config {
        data_dir: None,
        output_dir: folder(),
    })
}
fn init(server: &mut Server) {
    let response=server.respond(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})).unwrap();
    assert_eq!(response["result"]["protocolVersion"], "2025-11-25");
    assert!(server
        .respond(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .is_none());
}
fn spec(server: &Server, title: &str) -> Value {
    json!({"title":title,"students":["Ana","Bruno"],"same_questions":true,"seed":2026,
        "question_ids":[server.bank.questions[0].id.to_string()],
        "questions":[{"title":"Autoral","category":server.bank.questions[0].category,"text":"Quanto é 2 + 2?",
            "answers":[{"text":"4","correct":true},{"text":"5","correct":false}]}]})
}
fn modern(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}});
    json!({"jsonrpc":"2.0","id":"modern","method":method,"params":params})
}

#[test]
fn protocol_supports_legacy_and_stateless_clients_and_strict_errors() {
    let mut s = demo();
    assert_eq!(
        s.respond(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .unwrap()["error"]["code"],
        -32000
    );
    let discovery = s.respond(modern("server/discover", json!({}))).unwrap();
    assert_eq!(discovery["result"]["resultType"], "complete");
    assert_eq!(discovery["result"]["supportedVersions"][0], "2026-07-28");
    let tools = s.respond(modern("tools/list", json!({}))).unwrap();
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 10);
    assert_eq!(
        tools["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "test-craft"
    );
    let mut unsupported = modern("tools/list", json!({}));
    unsupported["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2099-01-01");
    assert_eq!(s.respond(unsupported).unwrap()["error"]["code"], -32022);
    let mut malformed = modern("tools/list", json!({}));
    malformed["params"]["_meta"]
        .as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/clientCapabilities");
    assert_eq!(s.respond(malformed).unwrap()["error"]["code"], -32602);
    init(&mut s);
    assert_eq!(
        s.respond(json!({"jsonrpc":"2.0","id":2,"method":"unknown"}))
            .unwrap()["error"]["code"],
        -32601
    );
    assert_eq!(
        s.respond(
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"unknown"}})
        )
        .unwrap()["error"]["code"],
        -32602
    );
    let result=s.respond(json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"exam_preview","arguments":{"draft_id":"missing"}}})).unwrap();
    assert_eq!(result["result"]["isError"], true);
    let prompt=s.respond(modern("prompts/get",json!({"name":"elaborar_prova","arguments":{"orientacoes":"Cinco questões de física para a turma A"}}))).unwrap();
    assert!(prompt["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("Cinco questões"));
}

#[test]
fn schemas_are_object_roots_with_resolvable_local_references() {
    fn check(value: &Value, root: &Value) {
        if let Some(reference) = value.get("$ref").and_then(Value::as_str) {
            let resolved = root
                .pointer(reference.strip_prefix('#').expect("local references only"))
                .expect("unresolved schema reference");
            assert!(resolved.is_object() && !resolved.as_object().unwrap().is_empty());
        }
        match value {
            Value::Object(o) => {
                for v in o.values() {
                    check(v, root)
                }
            }
            Value::Array(a) => {
                for v in a {
                    check(v, root)
                }
            }
            _ => {}
        }
    }
    let tools: Value = serde_json::from_str(TOOLS).unwrap();
    for tool in tools.as_array().unwrap() {
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{}", tool["name"]);
        check(schema, schema);
    }
}

#[test]
fn pagination_exact_ids_and_validation_cache_do_not_expose_image_bytes() {
    let mut s = demo();
    s.bank.questions[0].id = u64::MAX;
    s.bank.questions[0].pictures.push(Picture {
        name: "Teste".into(),
        data: include_bytes!("../../assets/test-craft.png")
            .as_slice()
            .into(),
        ..Default::default()
    });
    s.index();
    let first = s
        .tool("question_search", json!({"limit":1,"status":"ready"}))
        .unwrap();
    assert_eq!(first["items"][0]["id"], u64::MAX.to_string());
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert_eq!(first["next_offset"], 1);
    let checked = s.validation.len();
    let next = s
        .tool(
            "question_search",
            json!({"limit":1,"offset":1,"status":"ready"}),
        )
        .unwrap();
    assert_ne!(first["items"][0]["id"], next["items"][0]["id"]);
    assert_eq!(s.validation.len(), checked);
    let q = s
        .tool("question_get", json!({"id":u64::MAX.to_string()}))
        .unwrap();
    assert!(q["pictures"][0]["bytes"].as_u64().unwrap() > 0);
    assert!(q["pictures"][0].get("data").is_none());
    assert!(q.get("source_xml").is_none());
    assert!(s.tool("question_search", json!({"limit":0})).is_err());
    assert!(s.tool("question_search", json!({"surprise":true})).is_err());
    let categories = s.tool("category_list", json!({"limit":1})).unwrap();
    assert_eq!(categories["items"].as_array().unwrap().len(), 1);
}

#[test]
fn mixed_authored_and_bank_exam_is_cached_reviewable_and_exported_without_resampling() {
    let mut s = demo();
    let original = serde_json::to_value(&s.bank).unwrap();
    let args = spec(&s, "Prova MCP");
    let prepared = s.tool("exam_prepare", args.clone()).unwrap();
    let id = prepared["draft_id"].as_str().unwrap().to_owned();
    assert_eq!(prepared["questions_per_student"], 2);
    assert!(!s.config.output_dir.exists());
    assert_eq!(s.tool("exam_prepare", args).unwrap()["draft_id"], id);
    let hidden = s.tool("exam_preview", json!({"draft_id":id})).unwrap();
    assert!(hidden["questions"][0].get("answer_key").is_none());
    assert!(hidden["questions"][0]["answers"][0]
        .get("correct")
        .is_none());
    let teacher = s
        .tool("exam_preview", json!({"draft_id":id,"include_key":true}))
        .unwrap();
    let other = s
        .tool(
            "exam_preview",
            json!({"draft_id":id,"student_index":1,"include_key":true}),
        )
        .unwrap();
    for (q, p) in teacher["questions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(other["questions"].as_array().unwrap())
    {
        assert_eq!(q["answer_key"], p["answer_key"]);
        assert!(!q["category"].as_str().unwrap().starts_with("MCP_"));
    }
    s.tool("exam_reorder", json!({"draft_id":id,"order":[1,0]}))
        .unwrap();
    assert_eq!(
        s.tool("exam_preview", json!({"draft_id":id})).unwrap()["questions"][0]["title"],
        "Autoral"
    );
    s.tool("exam_reorder", json!({"draft_id":id,"order":[1,0]}))
        .unwrap();
    assert_eq!(s.drafts[&id].batch.question_order, vec![0, 1]);
    s.tool("exam_reorder", json!({"draft_id":id,"order":[1,0]}))
        .unwrap();
    let batch_json = serde_json::to_value(&s.drafts[&id].batch).unwrap();
    let output = s.tool("exam_export", json!({"draft_id":id})).unwrap();
    assert_eq!(
        output,
        s.tool("exam_export", json!({"draft_id":id})).unwrap()
    );
    for name in ["exam_pdf", "answer_key_pdf"] {
        let bytes = std::fs::read(output[name].as_str().unwrap()).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    }
    let reopened: Batch = serde_json::from_slice(
        &std::fs::read(PathBuf::from(output["folder"].as_str().unwrap()).join("lote.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(batch_json, serde_json::to_value(reopened).unwrap());
    assert_eq!(serde_json::to_value(&s.bank).unwrap(), original);
    assert!(s
        .tool("exam_reorder", json!({"draft_id":id,"order":[0,1]}))
        .is_err());
    s.tool("exam_discard", json!({"draft_id":id})).unwrap();
    assert!(PathBuf::from(output["exam_pdf"].as_str().unwrap()).exists());
}

#[test]
fn database_refresh_is_read_only_and_exports_are_visible_in_application_history() {
    let root = folder();
    let data = root.join("data");
    let (mut writer, mut bank) = crate::storage::BankStore::open(&data).unwrap();
    let database = data.join("banco.sqlite3");
    let mut s = Server::new(Config {
        data_dir: Some(data.clone()),
        output_dir: root.join("output"),
    });
    let first = s.tool("bank_status", json!({})).unwrap();
    s.tool("question_search", json!({"status":"ready"}))
        .unwrap();
    let checked = s.validation.len();
    assert!(checked > 1);
    let old = bank.clone();
    bank.questions[0].title = "Alterada em outra janela".into();
    writer.save(&bank, Some(&old)).unwrap();
    let changed = s.tool("bank_status", json!({})).unwrap();
    assert_ne!(first["bank_revision"], changed["bank_revision"]);
    assert_eq!(
        s.validation.len(),
        checked - 1,
        "unchanged questions keep their cached validation"
    );
    assert_eq!(s.bank.questions[0].title, bank.questions[0].title);
    let args = spec(&s, "Histórico MCP");
    let id = s.tool("exam_prepare", args).unwrap()["draft_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let output = s.tool("exam_export", json!({"draft_id":id})).unwrap();
    assert_eq!(output["history_saved"], true);
    let reopened =
        export_history::read(&data, &PathBuf::from(output["folder"].as_str().unwrap())).unwrap();
    assert_eq!(
        serde_json::to_value(reopened).unwrap(),
        serde_json::to_value(&s.drafts[&id].batch).unwrap()
    );
    assert!(database.exists());
    let (_, again) = crate::storage::BankStore::open(&data).unwrap();
    assert_eq!(again.questions, bank.questions);
    let missing = root.join("does-not-exist");
    let mut unconfigured = Server::new(Config {
        data_dir: Some(missing.clone()),
        output_dir: root.join("unused"),
    });
    assert!(unconfigured
        .respond(modern("server/discover", json!({})))
        .unwrap()
        .get("error")
        .is_none());
    assert!(unconfigured.tool("bank_status", json!({})).is_err());
    assert!(!missing.exists());
}

#[test]
fn bounds_expiration_and_invalid_specs_are_actionable_errors() {
    let mut s = demo();
    let mut args = spec(&s, "Limite");
    args["students"] = json!(["Ana\nBruno"]);
    assert!(s.tool("exam_prepare", args).is_err());
    for i in 0..4 {
        let args = spec(&s, &format!("Prova {i}"));
        s.tool("exam_prepare", args).unwrap();
    }
    let args = spec(&s, "Excede");
    assert!(s
        .tool("exam_prepare", args)
        .unwrap_err()
        .contains("4 prévias"));
    for d in s.drafts.values_mut() {
        d.created = Instant::now() - TTL - Duration::from_secs(1);
    }
    let args = spec(&s, "Após expirar");
    assert!(s.tool("exam_prepare", args).is_ok());
    assert_eq!(s.drafts.len(), 1);
    assert!(s.tool("question_validate",json!({"title":"Erro","category":"Teste","text":"{=1/0}","answers":[{"text":"1","correct":true},{"text":"2","correct":false}]})).is_err());
}

#[test]
fn quotas_honor_difficulty_include_authored_questions_and_reject_shortages() {
    let mut s = demo();
    let category = s.bank.questions[0].category.clone();
    let title = s.bank.questions[0].title.clone();
    let selected_id = s.bank.questions[0].id;
    for q in &mut s.bank.questions {
        q.difficulty = Some(if q.id == selected_id {
            QuestionDifficulty::Easy
        } else {
            QuestionDifficulty::Hard
        });
    }
    s.index();
    let args = json!({"title":"Quotas","students":["Ana"],"same_questions":true,
        "pools":[{"category":category,"count":1,"difficulty":"Easy"}],
        "questions":[{"title":"Autoral na mesma categoria","category":category,"difficulty":"Easy",
            "text":"Quanto é 2 + 2?","answers":[{"text":"4","correct":true},{"text":"5","correct":false}]}]});
    let id = s.tool("exam_prepare", args).unwrap()["draft_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let questions = &s.drafts[&id].batch.students[0].questions;
    assert_eq!(questions.len(), 2);
    assert_eq!(questions[0].title, title);
    assert_eq!(questions[1].title, "Autoral na mesma categoria");
    assert!(questions.iter().all(|q| q.category == category));
    assert!(s
        .tool(
            "exam_prepare",
            json!({"title":"Insuficiente","students":["Ana"],
        "pools":[{"category":category,"count":2,"difficulty":"Easy"}]})
        )
        .unwrap_err()
        .contains("prontas e válidas"));
    assert!(s.tool("exam_prepare",json!({"title":"Sobreposta","students":["Ana"],
        "pools":[{"category":category,"count":1},{"category":category,"count":1,"difficulty":"Easy"}]})).unwrap_err().contains("sobrepostos"));
    assert_eq!(
        s.drafts.len(),
        1,
        "failed selections must not create drafts"
    );
}

#[test]
fn stdio_handles_eof_parse_errors_notifications_and_oversized_frames() {
    let frames = [
        "{bad".to_owned(),
        serde_json::to_string(&modern("tools/list", json!({}))).unwrap(),
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":99}}"#
            .to_owned(),
        serde_json::to_string(&modern(
            "tools/call",
            json!({"name":"bank_status","arguments":{}}),
        ))
        .unwrap(),
    ]
    .join("\n");
    let mut output = Vec::new();
    serve(
        Config {
            data_dir: None,
            output_dir: folder(),
        },
        Cursor::new(frames),
        &mut output,
    )
    .unwrap();
    let messages: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["error"]["code"], -32700);
    assert_eq!(messages[2]["result"]["structuredContent"]["demo"], true);
    let mut output = Vec::new();
    serve(
        Config {
            data_dir: None,
            output_dir: folder(),
        },
        Cursor::new(vec![b'x'; 4 * 1024 * 1024 + 10]),
        &mut output,
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap()["error"]["code"],
        -32600
    );
}
