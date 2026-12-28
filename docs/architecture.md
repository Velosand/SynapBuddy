# Client architecture

## Dependency direction

The Cargo packages keep the platform-specific boundary small. Add a new crate when a module has independent consumers, platform constraints or a meaningful dependency boundary.

| Owner | Responsibilities |
| --- | --- |
| [Core notebook](../crates/core/src/notebook.rs) | Workspace and note UUIDs, revisions, metadata, ordering, selection, migration |
| [Markdown](../crates/core/src/markdown.rs) | Pulldown-cmark events, original byte ranges, display spans and extension references |
| [Rich data](../crates/core/src/rich.rs) | Versioned inert JSON objects, typed cells, strokes, connected cards, validation |
| [Sync](../crates/sync/src/lib.rs) | Yrs projection, validation, SQLite and IndexedDB checkpoints |
| [Agents](../crates/cli/src/main.rs) | Native CLI and scoped MCP access |
| [Cloud](../crates/app/src/workspace/cloud.rs) | Device pairing, WebSocket transport, presence and workspace selection |
| [Storage](../crates/app/src/storage.rs) | Local files or browser storage, stale detection, import, export |
| [Design](../crates/app/src/design.rs) | Semantic theme, Fluent messages, controls and icons |
| [Application shell](../crates/app/src/workspace.rs) | Window lifecycle, navigation, settings, save feedback and editor coordination |
| [Editor](../crates/app/src/editor.rs) | Text input, Unicode selection, formatting, undo/redo and live styles |
| [Block views](../crates/app/src/blocks.rs) | Interaction, component history and sidecar updates |

The shared core is independent of GPUI and storage APIs. The application uses one resizable native window or one GPUI browser canvas. The [web shell](../web/index.html) loads Wasm and the platform creates the canvas. No user note data goes through the static server.

## Editing and persistence

Live and Source share one Markdown buffer, source offsets and undo stack. The [live projection](../crates/core/src/markdown/live.rs) maps each line to visible text runs, skipping recognized formatting delimiters. GPUI lays out each run and maps pointer positions and selections back to the original UTF-8 bytes. Edits replace source ranges without regenerating the document. Fenced interactive components occupy their own rows. The [live editor](../crates/app/src/editor/live.rs) mounts each distinct component once and keeps its view alive during text edits.

An editor change updates the model and revision, then storage checks the prior file contents and saves the changed document. Rich components emit a separate JSON update. A drag is one gesture. A sidecar edit leaves its Markdown reference intact. The first instance of a repeated asset in a page is interactive and later references display its path. New assets are written before their references. Removing a reference keeps the asset for other documents.

The [page drawing controller](../crates/app/src/workspace/ink.rs) mounts a transparent drawing layer above the scrollable Live page. The toolbox and inspector stay fixed. In writing mode the layer passes pointer input through. Artwork uses normalized horizontal positions and a fixed vertical reference. Objects do not follow individual paragraphs during text reflow. The optional [per-note drawing file](workspace.md) is independent of the body and is included in transfers.

The manifest tracks membership and the active note. Import validates IDs, sidecars and references before adding documents. The manifest is written last. Current storage uses synchronous I/O and loads all documents into memory. See [persistence and recovery](workspace.md) for constraints. Future indexing and background writes must preserve external edits and report errors before treating changes as durable.

## Public and private ownership

Keep both local clients, the editor, local formats, schemas, import/export and client integrations in this MIT repository. It must build from an independent clone. Keep the Cargo workspace, tooling and lockfile self-contained.

Use an independent private repository for accounts, hosted storage, authorization, subscriptions, workspace membership, synchronization, migrations and deployment. Use separate Git histories, credentials and release processes. Never ship service secrets to a client. Keep the [public API contract](cloud.md) with the client. Private service tests should consume released contracts. Local file revisions are not a collaboration protocol.

See [the roadmap](roadmap.md) for future product scope and the [offline collaboration tests](sync.md).
