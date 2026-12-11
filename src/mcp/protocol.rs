use super::*;
use std::io::{self, BufRead, Read, Write};

const MODERN: &str = "2026-07-28";
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const FRAME_LIMIT: usize = 4 * 1024 * 1024;

fn identity() -> Value {
    json!({"name":"test-craft","title":"Test Craft — elaboração de provas","version":env!("CARGO_PKG_VERSION")})
}
fn versions() -> Vec<&'static str> {
    std::iter::once(MODERN)
        .chain(LEGACY.iter().copied())
        .collect()
}
fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

impl Server {
    /// Dispatch one frame, without mixing diagnostics into the protocol stream.
    pub fn respond(&mut self, request: Value) -> Option<Value> {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        if !request.is_object()
            || request["jsonrpc"] != "2.0"
            || !request["method"].is_string()
            || (request.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            return Some(error(Value::Null, -32600, "Invalid JSON-RPC request"));
        }
        let method = request["method"].as_str().unwrap();
        if request.get("id").is_none() {
            if method == "notifications/initialized" && self.legacy_version.is_some() {
                self.initialized = true;
            }
            return None;
        }
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
        if !params.is_object() {
            return Some(error(id, -32602, "params must be an object"));
        }
        let declared = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
        if params["_meta"]
            .get("io.modelcontextprotocol/protocolVersion")
            .is_some()
            && declared.is_none()
        {
            return Some(error(
                id,
                -32602,
                "protocolVersion in _meta must be a string",
            ));
        }
        let modern = declared.is_some();
        if let Some(version) = declared {
            if version != MODERN {
                let mut response = error(id, -32022, "Unsupported protocol version");
                response["error"]["data"] = json!({"requested":version,"supported":versions()});
                return Some(response);
            }
            if !params["_meta"]["io.modelcontextprotocol/clientCapabilities"].is_object() {
                return Some(error(id, -32602, "Missing clientCapabilities in _meta"));
            }
        } else if method != "initialize" && method != "ping" && !self.initialized {
            return Some(error(
                id,
                -32000,
                "Send initialize and notifications/initialized, or use per-request MCP metadata",
            ));
        }
        let result: Result<Value, (i64, String)> = match method {
            "initialize" if !modern => {
                if self.legacy_version.is_some() {
                    Err((-32600, "Already initialized".into()))
                } else if !params["protocolVersion"].is_string()
                    || !params["capabilities"].is_object()
                    || !params["clientInfo"]["name"].is_string()
                    || !params["clientInfo"]["version"].is_string()
                {
                    Err((-32602, "Invalid initialize parameters".into()))
                } else {
                    let requested = params["protocolVersion"].as_str().unwrap();
                    let selected = if LEGACY.contains(&requested) {
                        requested
                    } else {
                        LEGACY[0]
                    };
                    self.legacy_version = Some(selected.to_owned());
                    Ok(json!({"protocolVersion":selected,"serverInfo":identity(),
                        "capabilities":{"tools":{"listChanged":false},"prompts":{"listChanged":false}},"instructions":INSTRUCTIONS}))
                }
            }
            "server/discover" if modern => Ok(json!({"supportedVersions":versions(),
                "capabilities":{"tools":{"listChanged":false},"prompts":{"listChanged":false}},
                "instructions":INSTRUCTIONS,"ttlMs":300000,"cacheScope":"public"})),
            "ping" => Ok(json!({})),
            "tools/list" => {
                if params.get("cursor").is_some_and(|v| !v.is_null()) {
                    Err((
                        -32602,
                        "No continuation cursor: all tools fit in one page".into(),
                    ))
                } else {
                    Ok(
                        json!({"tools":serde_json::from_str::<Value>(TOOLS).unwrap(),"ttlMs":300000,"cacheScope":"public"}),
                    )
                }
            }
            "tools/call" => {
                let tools: Value = serde_json::from_str(TOOLS).unwrap();
                let name = params["name"].as_str().unwrap_or("");
                if !tools.as_array().unwrap().iter().any(|t| t["name"] == name) {
                    Err((-32602, format!("Unknown tool: {name}")))
                } else {
                    let args = params
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    let (value, failed) = match self.tool(name, args) {
                        Ok(value) => (value, false),
                        Err(message) => (json!({"error":message}), true),
                    };
                    Ok(
                        json!({"content":[{"type":"text","text":serde_json::to_string(&value).unwrap()}],
                        "structuredContent":value,"isError":failed}),
                    )
                }
            }
            "prompts/list" => Ok(
                json!({"prompts":[{"name":"elaborar_prova","description":"Transformar orientações do professor em seleção, prévia e PDFs conferidos.",
                "arguments":[{"name":"orientacoes","description":"Orientações do professor: tema, nível, quantidades, alunos, cabeçalho e restrições.","required":true}]}]}),
            ),
            "prompts/get" => {
                if params["name"] != "elaborar_prova"
                    || !params["arguments"]["orientacoes"].is_string()
                {
                    Err((
                        -32602,
                        "Use elaborar_prova with string argument orientacoes".into(),
                    ))
                } else if params["arguments"]["orientacoes"].as_str().unwrap().len() > 20000 {
                    Err((-32602, "Orientações excedem 20.000 bytes".into()))
                } else {
                    Ok(
                        json!({"description":"Elaborar prova no Test Craft", "messages":[{"role":"user","content":{"type":"text",
                    "text":format!("{INSTRUCTIONS}\n\nOrientações do professor:\n{}",params["arguments"]["orientacoes"].as_str().unwrap())}}]}),
                    )
                }
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(mut result) => {
                if modern {
                    result["resultType"] = json!("complete");
                    result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":identity()});
                }
                json!({"jsonrpc":"2.0","id":id,"result":result})
            }
            Err((code, message)) => error(id, code, &message),
        })
    }
}

/// Newline-delimited JSON-RPC over stdio, also usable with in-memory test pipes.
/// Reads at most FRAME_LIMIT+1 bytes, even if a peer omits the newline entirely.
pub fn serve(config: Config, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut server = Server::new(config);
    loop {
        let mut frame = Vec::new();
        let count = (&mut input)
            .take((FRAME_LIMIT + 1) as u64)
            .read_until(b'\n', &mut frame)?;
        if count == 0 {
            break;
        }
        let oversized = frame.len() > FRAME_LIMIT;
        let response = if oversized {
            Some(error(
                Value::Null,
                -32600,
                "MCP frame exceeds 4 MiB; connection closed",
            ))
        } else if frame.iter().all(u8::is_ascii_whitespace) {
            continue;
        } else {
            match serde_json::from_slice(&frame) {
                Ok(request) => server.respond(request),
                Err(_) => Some(error(Value::Null, -32700, "Parse error")),
            }
        };
        if let Some(response) = response {
            serde_json::to_writer(&mut output, &response)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
        if oversized {
            break;
        }
    }
    Ok(())
}
