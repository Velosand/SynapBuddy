# SynapBuddy architecture

## What runs today

- [synapbuddy-core](../crates/core/src/lib.rs) owns note identity, text, naming, selection and the versioned snapshot format. It has no GPUI, filesystem, browser or account dependencies.
- [synapbuddy](../crates/app/src/main.rs) starts native GPUI or its single-threaded WebAssembly backend. [Workspace](../crates/app/src/workspace.rs) connects the note list, [plain-text input](../crates/app/src/editor.rs) and save status to the model.
- [Storage](../crates/app/src/storage.rs) handles persistence. Only this module needs to know where a notebook lives. [The browser shell](../web/index.html) loads the compiled app and contains no note logic.

Each edit or selection change saves the entire version 1 JSON snapshot synchronously. A missing snapshot loads the starter note. Invalid snapshots and unknown fields fail closed. Desktop holds an advisory lock and replaces the file through a temporary file in the same directory. The web build uses localStorage. Both check for changes since the last read. This check cannot serialize concurrent edits from two browser tabs. If a save fails, the current edits stay in memory and the status bar reports the error. Copy unsaved text before closing.

The snapshot is a small-notebook starting point. It is plain text, has no history or encryption, and is subject to browser quotas. It is separate from any future network format. The browser build needs the static assets available on load. There is no service worker yet.

## Public and private ownership

Keep both local clients, the editor, local formats, import/export and any client-side service integration in this MIT repository. A public clone must always build and run independently. Keep the Cargo workspace, CI and lockfile self-contained.

Use an independent private repository for the optional service. That repository owns authentication, subscription enforcement, membership and workspace permissions, durable cloud storage, synchronization, migrations and deployment. Use separate Git remotes, CI credentials and release jobs. Nothing shipped to the browser or desktop can be treated as secret. Do not put server code behind a Cargo feature in this repository.

## Order of work

1. **Local data first.** Decide whether users should own a directory of Markdown files or an app-managed store. Add round-trip export and a migration from v1 before changing the format. Move large writes off the UI thread, introduce per-note persistence, and evaluate IndexedDB or OPFS for the web. Keep document IDs stable when files move.
2. **Editor and navigation.** Build undo/redo, Markdown editing, search and links above the core model. Keep the editor independent of the persistence transport. Test native input, browser input, reload, malformed data and storage failures on both builds.
3. **Optional hosting.** When the first hosted feature has a concrete use case, define a versioned public wire contract and fixtures here. Pin the released contract in private CI and test both sides against the fixtures. Introduce globally unique document and workspace IDs, revisions, retry semantics and conflict recovery before enabling sync. Current numeric IDs are notebook-local.
4. **Teams and billing.** Opt users into hosted workspaces explicitly. Authorize every operation in the service. Test permission revocation, expired subscriptions, offline edits and reconnects. Local notebooks must remain usable without an account or service connection.

## Smoke check

In a fresh data directory or browser profile, create a second note, type multiple lines including non-ASCII text, switch notes and reopen the app. Confirm selection and text survived. Try a long paste, then resize and use the sidebar toggle. On desktop check a second launch against the same directory. In the browser test a stale tab after an edit elsewhere and verify the newer data survives.
