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

## Using the notebook

- **New note** starts in Live mode. Type a Markdown heading for a title or simply start writing. The first nonblank line names the note. Search matches the Markdown body.
- **Read** renders the note and its components. Click a text block to edit it in place. Done or Escape returns to the rendered block. **Live** styles the Markdown as you type. **Source** edits the same original body without syntax styling. The workspace maintains the metadata header.
- **Table**, **Drawing** and **Canvas** insert structured content. In Read they append to the document. In Live and Source they replace the current selection. Use Done or Enter to confirm a table or card edit, Escape to cancel. Drag to draw or move a card. See [block controls](docs/blocks.md).
- **Settings** follows system light and dark appearance by default. Choose a fixed appearance, apply custom theme JSON, switch languages between English and Polish, reload external changes, or copy and import a workspace bundle.
- Use Ctrl on Windows/Linux or Command on macOS with N for a new note, F for search, comma for settings, B and I for emphasis, Z for undo and Shift+Z for redo. F11 toggles desktop fullscreen. Browsers can reserve shortcuts. Buttons provide access to the editor commands.

## Your files

Desktop uses the OS local application data directory. On Windows this is normally `%LOCALAPPDATA%\SynapBuddy\data`. Set `SYNAPBUDDY_DATA_DIR` to an alternate directory before launching to create or open a separate workspace. Only one desktop instance can open a directory at a time.

Browser notes live in this browser profile's local storage under `synapbuddy.v2/`. Keep the same scheme, hostname and port to reopen them. Use one editing tab. Clearing site data or ending a private browsing session may erase them. The browser build needs its static assets available at launch.

Desktop and browser stores are independent. Use Settings → Export and copy the JSON into Settings → Import in the destination. The bundle contains all documents and referenced supported blocks. Keep a backup of important data. Local files and bundles are plain text. An old `notebook.json` or `synapbuddy.notebook` snapshot migrates on first launch and the original stays in place.

## Scope of this build

This is an early foundation for small notebooks. Text and component changes save synchronously. Each document is an individual Markdown file tracked by a manifest. External edits require Reload. The canvas is bounded, history is in memory, and unsupported extensions remain inert. Cloud sync, accounts, collaborative editing, executable plugins, CLI and MCP tools are future work.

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
