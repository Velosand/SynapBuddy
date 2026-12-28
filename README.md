# SynapBuddy

A local-first notebook built with Rust and [GPUI](https://github.com/zed-industries/gpui). The desktop and browser builds share the same interface and note model. No sign-in, service, network API or private checkout is needed to edit notes.

This is the foundation. Create a note, type plain text, switch notes and reopen the app. The first nonblank line names the note. Changes and selection save automatically. Use the sidebar button to open the note list in narrow windows.

## Desktop

Install current stable Rust and the [GPUI platform prerequisites](https://gpui.rs/get-started). On Windows use the MSVC Rust toolchain, Visual Studio C++ build tools and Windows SDK. Run from this repository's root.

```sh
cargo run --locked -p synapbuddy
```

The desktop build stores `notebook.json` in the OS local application data directory. On Windows this is normally `%LOCALAPPDATA%\SynapBuddy\data`. Set `SYNAPBUDDY_DATA_DIR` to an alternate directory for testing. Only one desktop instance can open a directory at a time.

## Browser

Use Python 3.10+ and a browser with WebGPU or WebGL2. Install the Wasm target and the CLI matching the version of `wasm-bindgen` in the lockfile once.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
python web/build.py --serve
```

Open [http://127.0.0.1:8080](http://127.0.0.1:8080). Stop with Ctrl+C and rerun after changes. On systems where Python is named `python3`, use that command. Running without `--serve` just builds the static files in `web/dist/`. Serve those files over HTTP on loopback or HTTPS with the correct `application/wasm` MIME type. The local Python server only serves static assets.

Browser notes live in this browser profile's local storage under `synapbuddy.notebook`. Keep the same scheme, hostname and port to reopen them. Use one editing tab. Clearing site data or ending a private browsing session may erase them. Desktop and browser have independent notebooks.

## Development

```sh
cargo fmt --all --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p synapbuddy --target wasm32-unknown-unknown -- -D warnings
```

For a quick model-only check use `cargo test --locked -p synapbuddy-core`. See [architecture and next steps](docs/architecture.md) for the public boundary, storage limits and integration plan.

## Licensing

SynapBuddy source is [MIT licensed](LICENSE). Dependencies retain their own licenses, including GPUI under Apache-2.0. The bundled IBM Plex Sans fonts are under the [SIL Open Font License 1.1](assets/fonts/license.txt) and come from [GPUI's font assets](https://github.com/zed-industries/gpui/tree/65540dc32469966a7504550f8c730b05b355ec56/assets/fonts/ibm-plex-sans). Keep their notices with distributions.
