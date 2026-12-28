//! Newline-delimited JSON-RPC, supporting both handshake and per-request MCP.
use crate::{Tool, workspace};
use anyhow::Result;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

struct Server<'a> {
    root: &'a Path,
    writable: bool,
    definitions: Vec<Value>,
    initialized: bool,
}

impl Server<'_> {
    fn call(&self, params: &Value) -> Result<Value, Value> {
        let name = params["name"]
            .as_str()
            .ok_or_else(|| error(-32602, "Missing tool name"))?;
        if !self.definitions.iter().any(|d| d["name"] == name) {
            return Err(error(-32602, "Unknown or disabled tool"));
        }
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let result = serde_json::from_value::<Tool>(json!({(name):args}))
            .map_err(anyhow::Error::from)
            .and_then(|tool| {
                anyhow::ensure!(self.writable || tool.read_only(), "Read-only server");
                workspace::run(self.root, tool)
            });
        Ok(match result {
            Ok(data) => json!({
                "content":[{"type":"text","text":data.to_string()}],
                "structuredContent":data,
                "isError":false
            }),
            Err(e) => json!({"content":[{"type":"text","text":format!("{e:#}")}],"isError":true}),
        })
    }

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, Value> {
        let version = params["_meta"].get("io.modelcontextprotocol/protocolVersion");
        let info = json!({"name":"synapbuddy","version":env!("CARGO_PKG_VERSION")});
        let capabilities = json!({"tools":{}});
        if let Some(v) = version
            && v != MODERN
        {
            return Err(json!({
                "code":-32022, "message":"Unsupported protocol version",
                "data":{"supported":[MODERN], "requested":v}
            }));
        }
        let mut result = match method {
            "server/discover" if version.is_some() => json!({
                "supportedVersions":[MODERN], "capabilities":capabilities
            }),
            "initialize" if version.is_none() => {
                let v = params["protocolVersion"]
                    .as_str()
                    .ok_or_else(|| error(-32602, "Missing protocolVersion"))?;
                let negotiated = if LEGACY.contains(&v) { v } else { LEGACY[0] };
                self.initialized = true;
                json!({"protocolVersion":negotiated, "capabilities":capabilities, "serverInfo":info})
            }
            "ping" => json!({}),
            _ if !self.initialized && version.is_none() => {
                return Err(error(
                    -32600,
                    "Initialize first or provide request metadata",
                ));
            }
            "tools/list" => json!({"tools":self.definitions}),
            "tools/call" => self.call(params)?,
            _ => return Err(error(-32601, "Method not found")),
        };
        if version.is_some() {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":info});
            if matches!(method, "server/discover" | "tools/list") {
                result["ttlMs"] = json!(0);
                result["cacheScope"] = json!("private");
            }
        }
        Ok(result)
    }

    fn handle(&mut self, line: &str) -> Option<Value> {
        let Ok(request) = serde_json::from_str::<Value>(line) else {
            return Some(json!({"jsonrpc":"2.0","id":null,"error":error(-32700, "Parse error")}));
        };
        let id = &request["id"];
        let method = request["method"].as_str();
        if request["jsonrpc"] != "2.0"
            || method.is_none()
            || request.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64())
        {
            return Some(
                json!({"jsonrpc":"2.0","id":null,"error":error(-32600, "Invalid request")}),
            );
        }
        // Notifications receive no response and cannot invoke tools.
        request.get("id")?;
        Some(match self.dispatch(method?, &request["params"]) {
            Ok(data) => json!({"jsonrpc":"2.0","id":id,"result":data}),
            Err(err) => json!({"jsonrpc":"2.0","id":id,"error":err}),
        })
    }
}

fn error(code: i32, message: &str) -> Value {
    json!({"code":code, "message":message})
}

pub fn serve(root: &Path, writable: bool) -> Result<()> {
    let mut server = Server {
        root,
        writable,
        definitions: Tool::definitions(writable),
        initialized: false,
    };
    let mut output = io::stdout().lock();
    for message in io::stdin().lock().lines() {
        if let Some(reply) = server.handle(&message?) {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}
