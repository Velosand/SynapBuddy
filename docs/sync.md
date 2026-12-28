# Cloud replicas

A cloud workspace has its own local [workspace files](workspace.md). Choosing a cloud workspace leaves the user's local notebook separate. Sync operates on the cloud cache only. Desktop Markdown files remain readable and editable by external tools. Keep backups of both the files and the checkpoint, including unsent changes.

## Replica lifecycle

The [sync crate](../crates/sync/src/lib.rs) uses one Yrs document per workspace. A snapshot is a complete Yjs update v1. A delta requires its preceding history.

1. For a new cache, apply the server snapshot to a fresh replica. Seed it from the initial blank workspace only when the server is empty. Independently importing the same Markdown on multiple devices creates independent text inserts.
2. On restart, restore the local checkpoint. Capture the complete current set of logical files before applying incoming changes. This step includes edits made outside the app while it was closed.
3. Save a full checkpoint after capture. Send incremental updates while connected and exchange full snapshots on reconnect. Duplicate updates are idempotent.
4. Apply an incoming update on a candidate replica. Reject invalid or incomplete updates and request a full snapshot on reconnect. Validate the projected files and compare the previous contents before writing. Publish the manifest last.

A cached snapshot contains local and remote content, including unsent changes. The desktop stores the latest snapshot in a single SQLite row in `.synap/sync/state.db` within the cloud cache. The browser uses a base64 string in localStorage under a per-workspace key prefixed by `synapbuddy.sync.v1/`. The synchronous browser storage adapter can run out of quota, especially with large drawings. Clearing browser data discards unsynced changes. Neither cache offers end-to-end encryption. Never share checkpoints publicly.

## What merges

- Each note body is a Y.Text keyed by document UUID. The editor and external file changes go through the same UTF-8 diff. For a very large replacement the changed span is replaced in one operation after stripping the common prefix and suffix. Concurrent edits to the same words can still need human review.
- The root Y.Map `synapbuddy.workspace.v1` contains JSON-encoded keys and values. Membership, trash state and ordering are separate from the body. Concurrent appends at the same index use stable ID order. A device keeps its own selected note when possible. If two users trash the last remaining notes concurrently, a deterministic survivor stays visible.
- Managed front matter, including the revision number, is an opaque register. A revision describes the stored file, not the global order of edits. Prefer independent body changes when collaborating.
- Drawing objects, canvas cards, table rows and columns use their IDs. Separate registers hold position, color, label, style properties and cell values. Geometry arrays are atomic. Deletion wins over a concurrent property edit. Dangling connectors, canvas links and orphaned table cells are removed from the projection. Cross-field inconsistencies that cannot be repaired block materialization.
- A simultaneous write to the same scalar register resolves to one value using Yrs conflict ordering. The application cannot preserve both alternative scalar values in one field. An undo history is local to the current editor state and resets on remote text replacement.
- Live and Source transmit byte offsets for the current note's selection and caret. These are transient presence updates. They can lag during a concurrent edit and never become file contents.

The sync model accepts the workspace manifest, listed notes including trash, and supported v1 drawings, canvases and tables. Settings, themes and arbitrary workspace paths are excluded. Rich JSON is validated and re-encoded in canonical form. Unknown Markdown and comments remain part of the text.

## Verification

Run `cargo test --locked -p synapbuddy-sync`. The two-replica tests exercise an offline restart, external Unicode edits, concurrent object updates, note creation, trash, restore, table appends, card deletion, duplicate delivery, invalid paths and missing update history. The SQLite tests use isolated temporary directories.
