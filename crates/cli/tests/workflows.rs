use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

fn invoke(dir: &TempDir, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_synapbuddy-cli"))
        .arg("--workspace")
        .arg(dir.path())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn run(dir: &TempDir, args: &[&str]) -> Value {
    let output = invoke(dir, args, "");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn fails(dir: &TempDir, args: &[&str]) {
    let result = invoke(dir, args, "");
    assert!(!result.status.success(), "Unexpected success {args:?}");
    assert!(result.stdout.is_empty());
}

#[test]
fn edits_preserve_metadata_reject_stale_files_and_keep_selection() {
    let dir = TempDir::new().unwrap();
    let first = run(&dir, &["init", "# Roadmap\n\ntask task"]);
    fails(&dir, &["init"]);
    let id = first["id"].as_str().unwrap();
    let token = first["etag"].as_str().unwrap();
    fails(&dir, &["replace", id, "--etag", token, "task", "done"]);
    let path = dir.path().join(format!("Notes/{id}.md"));
    let file = fs::read_to_string(&path)
        .unwrap()
        .replacen("---\n", "---\ntags: [v1] # keep\n", 1);
    fs::write(&path, &file).unwrap();
    fails(&dir, &["write", id, "--etag", token, "new"]);
    fails(&dir, &["trash", id, "--etag", token]);
    assert_eq!(fs::read_to_string(&path).unwrap(), file);
    let read = run(&dir, &["read", id]);
    let edit = run(
        &dir,
        &[
            "replace",
            id,
            "--etag",
            read["etag"].as_str().unwrap(),
            "task task",
            "Finish CLI",
        ],
    );
    assert_eq!(edit["revision"], 2);
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("tags: [v1] # keep")
    );
    let changed = run(
        &dir,
        &[
            "rename",
            id,
            "--etag",
            edit["etag"].as_str().unwrap(),
            "Sprint",
        ],
    );
    assert_eq!(changed["revision"], 3);
    assert_eq!(run(&dir, &["read", id])["body"], "# Sprint\n\nFinish CLI");
    run(&dir, &["create", "another"]);
    assert_eq!(run(&dir, &["list"])["active"], id);
    assert_eq!(run(&dir, &["search", "cli"])["notes"][0]["line"], 3);
}

#[test]
fn moving_last_note_to_trash_preserves_the_original_and_page() {
    let dir = TempDir::new().unwrap();
    let first = run(&dir, &["init"]);
    let id = first["id"].as_str().unwrap();
    let page = format!("drawings/page-{id}.drawing.json");
    let asset = json!({"id":id,"version":1,"kind":"drawing","strokes":[]}).to_string();
    let stored = run(&dir, &["put-asset", &page, &asset]);
    assert_eq!(run(&dir, &["read", id])["has_page"], true);
    fails(&dir, &["put-asset", &page, &asset]);
    fails(&dir, &["put-asset", &page, &asset, "--etag", "wrong"]);
    fails(&dir, &["read-asset", &page.replace("page-", "PAGE-")]);
    let fresh = run(
        &dir,
        &[
            "put-asset",
            &page,
            &asset,
            "--etag",
            stored["etag"].as_str().unwrap(),
        ],
    );
    run(
        &dir,
        &["trash", id, "--etag", first["etag"].as_str().unwrap()],
    );
    assert_ne!(run(&dir, &["list"])["active"], id);
    assert_eq!(run(&dir, &["list", "--trash"])["notes"][0]["id"], id);
    assert_eq!(run(&dir, &["restore", id]), first);
    assert_eq!(run(&dir, &["read-asset", &page]), fresh);
}

#[test]
fn asset_validation_paths_and_workspace_lock() {
    let dir = TempDir::new().unwrap();
    let first = run(&dir, &["init"]);
    let lock = fs::File::open(dir.path().join("notebook.lock")).unwrap();
    lock.lock_shared().unwrap();
    run(&dir, &["list"]);
    fails(&dir, &["create", "busy"]);
    drop(lock);
    let path = "canvases/ideas.canvas.json";
    let body = "~~~synap:canvas\n{\"id\":\"ideas\",\"version\":1,\"source\":\"canvases/ideas.canvas.json\"}\n~~~";
    fails(&dir, &["create", body]);
    let asset =
        json!({"id":first["id"],"version":1,"kind":"canvas","cards":[],"links":[]}).to_string();
    for p in [
        "canvases/../out.canvas.json",
        "canvases/CON.canvas.json",
        ".synap/settings.json",
        "drawings/test.drawing.json",
    ] {
        fails(&dir, &["put-asset", p, &asset]);
    }
    run(&dir, &["put-asset", path, &asset]);
    let created = run(&dir, &["create", body]);
    let note = run(&dir, &["read", created["id"].as_str().unwrap()]);
    assert_eq!(note["assets"], json!([path]));
    let stdin = "# Heading\n\nA sentence.\n";
    let output = invoke(
        &dir,
        &[
            "write",
            created["id"].as_str().unwrap(),
            "--etag",
            created["etag"].as_str().unwrap(),
            "-",
        ],
        stdin,
    );
    assert!(output.status.success());
    assert_eq!(
        run(&dir, &["read", created["id"].as_str().unwrap()])["body"],
        stdin
    );
}

#[cfg(unix)]
#[test]
fn asset_directory_cannot_point_outside_workspace() {
    let dir = TempDir::new().unwrap();
    let other = TempDir::new().unwrap();
    let first = run(&dir, &["init"]);
    std::os::unix::fs::symlink(other.path(), dir.path().join("drawings")).unwrap();
    let asset = json!({"id":first["id"],"version":1,"kind":"drawing","strokes":[]}).to_string();
    fails(&dir, &["put-asset", "drawings/escape.drawing.json", &asset]);
    assert!(!other.path().join("escape.drawing.json").exists());
}

fn rpc(dir: &TempDir, flags: &[&str], messages: &[Value]) -> Vec<Value> {
    let data = messages
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let output = invoke(dir, flags, &data);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn mcp_legacy_read_only_enforced_for_unadvertised_calls_and_notifications() {
    let dir = TempDir::new().unwrap();
    let first = run(&dir, &["init", "Original"]);
    let messages = [
        json!({"id":1,"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tester","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"id":2,"jsonrpc":"2.0","method":"tools/list"}),
        json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"create","arguments":{"body":"unauthorized"}}}),
        json!({"id":3,"jsonrpc":"2.0","method":"tools/call","params":{"name":"create","arguments":{"body":"unauthorized"}}}),
        json!({"id":"read","jsonrpc":"2.0","method":"tools/call","params":{"name":"read","arguments":{"id":first["id"]}}}),
    ];
    let replies = rpc(&dir, &["mcp"], &messages);
    assert_eq!(replies.len(), 4);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 4);
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert_eq!(replies[2]["error"]["code"], -32602);
    assert_eq!(replies[3]["id"], "read");
    assert_eq!(
        replies[3]["result"]["structuredContent"]["body"],
        "Original"
    );
    assert_eq!(run(&dir, &["list"])["notes"].as_array().unwrap().len(), 1);
}

#[test]
fn mcp_modern_discovery_and_guarded_write() {
    let dir = TempDir::new().unwrap();
    let first = run(&dir, &["init"]);
    let meta = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"tester","version":"1"},"io.modelcontextprotocol/clientCapabilities":{}});
    let args = json!({"id":first["id"],"etag":first["etag"],"body":"-"});
    let replies = rpc(
        &dir,
        &["mcp", "--allow-write"],
        &[
            json!({"id":0,"jsonrpc":"2.0","method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01"}}}),
            json!({"id":1,"jsonrpc":"2.0","method":"server/discover","params":{"_meta":meta}}),
            json!({"id":2,"jsonrpc":"2.0","method":"tools/list","params":{"_meta":meta}}),
            json!({"id":3,"jsonrpc":"2.0","method":"tools/call","params":{"_meta":meta,"name":"write","arguments":args}}),
            json!({"id":4,"jsonrpc":"2.0","method":"tools/call","params":{"_meta":meta,"name":"write","arguments":args}}),
        ],
    );
    assert_eq!(replies[0]["error"]["code"], -32022);
    assert_eq!(replies[1]["result"]["resultType"], "complete");
    let tools = replies[2]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 11);
    assert!(
        tools
            .iter()
            .all(|t| t["description"].is_string() && t["inputSchema"]["type"] == "object")
    );
    assert_eq!(replies[3]["result"]["isError"], false);
    assert_eq!(replies[4]["result"]["isError"], true);
    assert_eq!(
        run(&dir, &["read", first["id"].as_str().unwrap()])["body"],
        "-"
    );
}
