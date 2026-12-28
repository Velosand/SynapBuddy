# SynapBuddy

A local-first notebook built with Rust and [GPUI](https://github.com/zed-industries/gpui). The desktop and WebAssembly clients share one editor, interface and file format. Use either without an account or a service.

## Try it

Run commands from this repository's root. For desktop, install current stable Rust and the [GPUI platform prerequisites](https://gpui.rs/get-started). On Windows use the MSVC Rust toolchain, Visual Studio C++ build tools and Windows SDK.

```sh
cargo run --locked --release -p synapbuddy
```

For the browser use Python 3.10+ and a browser with WebGPU or WebGL2. Install the Wasm target and the CLI matching the version of `wasm-bindgen` in the lockfile once.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
python web/build.py --serve
```

Open [http://127.0.0.1:8080](http://127.0.0.1:8080). Stop with Ctrl+C and run again after changes. On systems where Python is named `python3`, use that command. Running without `--serve` just builds the static files in `web/dist/`. Serve those files over HTTP on loopback or HTTPS with the `application/wasm` MIME type. The local Python server only serves static assets.

## Local or cloud

Choose **Use local workspace** on first launch, or press Escape. Local mode works without a service. **Settings → Workspace & account** lets you connect later. Connecting creates or opens a separate cloud workspace. To move existing notes, export the local notebook and import the bundle into the intended cloud workspace.

**Connect cloud account** opens the sign-in page in your browser. Sign in, choose **Connect this device**, copy the short-lived code, paste it into SynapBuddy and choose **Connect**. The default development service address is [localhost:47831](http://localhost:47831). Hosting the API requires the separate service. Set `SYNAPBUDDY_SERVER` to a trusted HTTPS origin without a trailing slash at build time for another deployment.

In Settings, enter a name to create a shared workspace or paste an invitation to join. Owners can copy a one-use editor invitation, review members, revoke access and recover an earlier checkpoint as a separate workspace. **Discuss** opens comments and [file attachments](docs/attachments.md). Use **Sign out and work locally** to return to the original notebook. Sign-out leaves offline files on disk and does not sign out of Clerk in the system browser.

Desktop uses the OS credential store when available. Browser credentials live in memory. After reloading, connect again or open the last cached workspace offline. On both platforms, edits made in a cloud cache while disconnected merge after reconnecting to the same workspace. Keep backups. See [replica behavior and limits](docs/sync.md) and [cloud protocol](docs/cloud.md).

## CLI and MCP

Build with `cargo build --locked -p synapbuddy-cli`. Run `synapbuddy-cli list` to inspect the local workspace. Use `synapbuddy-cli --workspace PATH mcp` for a read-only stdio MCP server. Add `--allow-write` after `mcp` for agent editing. See the [CLI and MCP guide](docs/agents.md) for all eleven tools and safe editing examples.

## Using the notebook

- **Live** opens by default. Write directly in the rendered page, select words to style them, or toggle bold before typing. Click a checklist box to change it. Enter continues a list, and Enter on an empty item leaves it.
- **Source** shows the underlying Markdown with syntax highlighting. Switch views without losing the text undo stack. The workspace maintains the metadata header separately.
- **Title** uses the first line of ordinary text in Live. A horizontal rule separates it from the body without inserting extra Markdown. Press Enter to start the body.
- **Draw on page** is the pencil in the vertical toolbox. Sketch across text and empty space, then select an object to move, resize, rotate, duplicate, reorder or style it. Drag an arrow or line between shapes to keep them connected. Slide an endpoint along an outline to pin it. Hold Ctrl or Command while dragging to detach. Double-click a shape or connector to type directly on it. Use Properties for stroke, fill, hatching, width, dashes and opacity. Press Done or choose the text tool to write through the drawing. Ctrl/Cmd+Shift+D switches between drawing and writing.
- **Table** and **Canvas** are also in the vertical toolbox. They insert a component below the current line or replace a selection. Use Done or Enter to confirm a cell or card edit. Previous embedded drawings stay editable. See [drawing and block controls](docs/blocks.md).
- **Notes** supports right-click and the three-dot menu. Rename with F2, duplicate a note with independent component files, copy Markdown or move a note to Trash. Restore it from the sidebar, even after restarting.
- **Settings** follows system light and dark appearance by default. Choose a fixed appearance, apply custom theme JSON, switch languages between English and Polish, reload external changes, or copy and import a workspace bundle.
- Use Ctrl on Windows/Linux or Command on macOS with N for a new note, F for search, comma for settings, B and I for emphasis, Z for undo and Shift+Z for redo. F11 toggles desktop fullscreen. Browsers can reserve shortcuts. Buttons provide access to the editor commands.

## Your files

Desktop uses the OS local application data directory. On Windows this is normally `%LOCALAPPDATA%\SynapBuddy\data`. Set `SYNAPBUDDY_DATA_DIR` to an alternate directory before launching to create or open a separate workspace. Only one desktop instance can open a directory at a time.

Browser notes live in this browser profile's local storage under `synapbuddy.v2/`. Keep the same scheme, hostname and port to reopen them. Use one editing tab. Clearing site data or ending a private browsing session may erase them. The browser build needs its static assets available at launch.

Local desktop and browser stores are independent. Use Settings → Export and copy the JSON into Settings → Import in the destination. The bundle contains active documents and referenced supported blocks. Bundles omit trash. Cloud sync includes trash. Keep a backup of important data. Local files and bundles are plain text. An old `notebook.json` or `synapbuddy.notebook` snapshot migrates on first launch and the original stays in place.

## Scope of this build

This is an early foundation for small notebooks. Text and component changes save synchronously. Each document is an individual Markdown file tracked by a manifest. SynapBuddy checks for external edits about once a second when idle. Drawings span the note width and up to 10,000 logical pixels vertically. Objects stay at page coordinates when the text changes. A drawing is stored separately and travels with the workspace bundle. Undo history is in memory. Cloud collaboration is experimental. The application opens owner and editor workspaces. Viewer access is currently API-only. Executable plugins are future work.

## Documentation

- [Architecture and repository boundaries](docs/architecture.md)
- [SynapBuddy Markdown](docs/markdown.md) and [rich block examples](docs/blocks.md)
- [Workspace files, agent edits and migration](docs/workspace.md)
- [Themes and localization](docs/design.md) and [JSON schemas](schemas/)
- [Product direction](docs/roadmap.md) and [manual test guide](docs/testing.md)

## Local checks

```sh
cargo fmt --all --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p synapbuddy --target wasm32-unknown-unknown -- -D warnings
python web/build.py
```

See the [isolated browser test](web/tests/README.md) for interaction checks. For a model-only test run `cargo test --locked -p synapbuddy-core`. Keep automated checks local.

## Licensing

SynapBuddy source is [MIT licensed](LICENSE). Dependencies retain their own licenses, including GPUI under Apache-2.0. The bundled IBM Plex Sans fonts are under the [SIL Open Font License 1.1](assets/fonts/license.txt) and come from [GPUI's font assets](https://github.com/zed-industries/gpui/tree/65540dc32469966a7504550f8c730b05b355ec56/assets/fonts/ibm-plex-sans). Keep their notices with distributions.
