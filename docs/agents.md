# Command line and MCP

Build the native executable from the client root with `cargo build --locked -p synapbuddy-cli`. The examples use PowerShell in this directory. The executable also works on Linux and macOS. Omit the `.exe` suffix there.

## Quick start

```powershell
$cli = ".\target\debug\synapbuddy-cli.exe"
$dir = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
$first = & $cli --workspace $dir init "# Project" | ConvertFrom-Json
& $cli --workspace $dir create "## Second note"
& $cli --workspace $dir list
& $cli --workspace $dir search "project"
$note = & $cli --workspace $dir read $first.id | ConvertFrom-Json
& $cli --workspace $dir replace $note.id --etag $note.etag "Project" "Release"
& $cli --workspace $dir read $note.id
```

Set `--workspace` **before** the command. If omitted, the CLI uses `SYNAPBUDDY_DATA_DIR` or the desktop default. Only `init` creates a workspace. Skip it when connecting an existing one. The CLI works on local desktop files. It does not authenticate with a cloud account or access browser storage. Editing a directory which the desktop app synchronizes can propagate those edits to other devices.

Use `--help` or `COMMAND --help` for arguments. Successful commands print JSON. Failures return a nonzero exit code with a message on stderr. Use UTF-8. In the CLI, `-` reads a whole Markdown body or asset JSON from stdin. Include only the Markdown body when creating or replacing notes. The CLI preserves the existing metadata envelope.

| CLI | MCP tool | Purpose |
| --- | --- | --- |
| `list [--trash]` | `list` | Active notes or recoverable trash |
| `search QUERY` | `search` | Case-insensitive text search with first matching line |
| `read ID` | `read` | Markdown body, etag, embedded assets and optional page drawing |
| `read-asset PATH` | `read_asset` | Structured JSON and etag |
| `create BODY` | `create` | Add a note without changing the open note |
| `write ID BODY --etag ETAG` | `write` | Replace a Markdown body |
| `replace ID FIND REPLACEMENT --etag ETAG` | `replace` | Edit one unique substring |
| `rename ID TITLE --etag ETAG` | `rename` | Change or insert a heading |
| `trash ID --etag ETAG` | `trash` | Move a note to recoverable trash |
| `restore ID` | `restore` | Restore a note and its attachments |
| `put-asset PATH ASSET [--etag ETAG]` | `put_asset` | Create or update a table, drawing or canvas |

## Configure an MCP client

Use the absolute binary and workspace paths on the machine running the client. A typical stdio configuration is

```json
{
  "mcpServers": {
    "synapbuddy": {
      "command": "C:\\SynapBuddy\\client\\target\\debug\\synapbuddy-cli.exe",
      "args": ["--workspace", "C:\\Notebooks\\Projects", "mcp"]
    }
  }
}
```

This exposes the first four tools. To authorize edits, append `"--allow-write"` after `"mcp"` and restart the MCP client. The workspace root stays fixed across calls. Anyone with access to this process can read the entire selected notebook, including trash and supported sidecars. Keep the scope narrow and review changes before authorizing an agent. Treat note contents as untrusted data.

The server accepts [newline-delimited JSON-RPC on stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio), including per-request MCP 2026-07-28 metadata and the older initialize handshake. Discover arguments with `tools/list`. MCP `body` is literal text, including a literal hyphen. Pass the `asset` argument as a JSON object.

## Safe editing

1. Read the note or asset. Preserve unrelated text, IDs and unknown Markdown fences. Prefer a unique replacement for small edits.
2. Use the returned `etag` on writes. It covers the exact file bytes including front matter. If the file changed, read again and reconcile. Never blindly retry a create after losing its response.
3. For an embed, save a complete validated [version 1 asset](blocks.md) before inserting the Markdown reference. Omit the etag to create a new asset. Existing assets require both the etag and unchanged asset UUID. Use `read`'s page path for a page drawing, without a fence. Changes to a shared sidecar affect every note referencing it.
4. CLI and MCP operations lock `notebook.lock` briefly. If busy, retry shortly. A sequence of calls is not a transaction. New documents are written before the manifest, so an interruption can leave an unlisted file. Keep backups. Editors that ignore advisory locks can still race a write.

Run the isolated, process-level tests with `cargo test --locked -p synapbuddy-cli`.
