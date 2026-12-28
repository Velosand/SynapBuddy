//! Native commands and MCP stdio expose exactly the same document operations.
mod mcp;
mod workspace;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use directories::ProjectDirs;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Local workspace root. Defaults to the desktop data directory.
    #[arg(long, env = "SYNAPBUDDY_DATA_DIR")]
    workspace: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a new local workspace with one note.
    Init {
        #[arg(default_value = "", value_parser = body_input)]
        body: String,
    },
    /// Serve this workspace via MCP on stdin/stdout.
    Mcp {
        /// Expose changes to the notebook. The default is read-only.
        #[arg(long)]
        allow_write: bool,
    },
    #[command(flatten)]
    Run(Tool),
}

// Only the CLI invokes these parsers. MCP text is always literal.
fn body_input(arg: &str) -> Result<String, String> {
    if arg != "-" {
        return Ok(arg.into());
    }
    let mut body = String::new();
    io::stdin()
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    Ok(body)
}

fn json_input(arg: &str) -> Result<Value, String> {
    serde_json::from_str(&body_input(arg)?).map_err(|e| e.to_string())
}

#[derive(Subcommand, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Tool {
    /// List notes by ID, title, revision and file etag. Set trash for removed notes.
    List {
        #[arg(long)]
        #[serde(default)]
        trash: bool,
    },
    /// Search active Markdown bodies for a case-insensitive substring.
    Search { query: String },
    /// Read Markdown without its managed header, including linked asset paths and the page drawing path.
    Read { id: Uuid },
    /// Read a table, drawing or canvas JSON file and its etag.
    ReadAsset { path: String },
    /// Create a note from a Markdown body. In the CLI, pass - for stdin.
    Create {
        #[arg(value_parser = body_input)]
        body: String,
    },
    /// Replace the Markdown body using the etag from read. In the CLI, pass - for stdin.
    Write {
        id: Uuid,
        #[arg(long)]
        etag: String,
        #[arg(value_parser = body_input)]
        body: String,
    },
    /// Replace one exact, unique substring without changing the rest of the Markdown body.
    Replace {
        id: Uuid,
        #[arg(long)]
        etag: String,
        find: String,
        replacement: String,
    },
    /// Rename an active note by editing or inserting a heading.
    Rename {
        id: Uuid,
        #[arg(long)]
        etag: String,
        title: String,
    },
    /// Move an active note to recoverable trash, preserving attachments.
    Trash {
        id: Uuid,
        #[arg(long)]
        etag: String,
    },
    /// Restore a trashed note by ID.
    Restore { id: Uuid },
    /// Store a complete version 1 asset object. Omit etag only when creating a file. In the CLI, pass - for stdin.
    PutAsset {
        path: String,
        #[arg(value_parser = json_input)]
        #[schemars(with = "std::collections::BTreeMap<String, Value>")]
        asset: Value,
        #[arg(long)]
        etag: Option<String>,
    },
}

impl Tool {
    fn read_only(&self) -> bool {
        matches!(
            self,
            Self::List { .. } | Self::Search { .. } | Self::Read { .. } | Self::ReadAsset { .. }
        )
    }

    /// The externally tagged variants carry the same argument object as a tool call.
    fn definitions(allow_write: bool) -> Vec<Value> {
        let schema = schemars::schema_for!(Tool);
        schema.as_value()["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|variant| {
                let (name, args) = variant["properties"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .next()
                    .unwrap();
                let read_only = matches!(name.as_str(), "list" | "search" | "read" | "read_asset");
                (read_only || allow_write).then(|| {
                    json!({
                        "name": name,
                        "description": variant["description"],
                        "inputSchema": args,
                        "annotations": {
                            "readOnlyHint": read_only,
                            "destructiveHint": !read_only && name != "create",
                            "openWorldHint": false
                        }
                    })
                })
            })
            .collect()
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = match cli.workspace {
        Some(path) => path,
        None => ProjectDirs::from("app", "", "SynapBuddy")
            .context("No local data directory")?
            .data_local_dir()
            .to_owned(),
    };
    let result = match cli.command {
        Command::Init { body } => workspace::init(&root, body)?,
        Command::Mcp { allow_write } => return mcp::serve(&root.canonicalize()?, allow_write),
        Command::Run(tool) => workspace::run(&root, tool)?,
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
