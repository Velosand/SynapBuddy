# Browser smoke test

Run from the client root with Node 20+, npm and Microsoft Edge. Use the same Rust and Wasm prerequisites as the [browser build](../../README.md).

```sh
python web/build.py
npm install --prefix target/smoke --no-audit --no-fund playwright-core@1.66.1
node web/tests/smoke.cjs --trace
```

The script launches a fresh headless browser, intercepts every request and serves the three required files from `web/dist` in memory. It does not start a server or use a personal browser profile. Set `SYNAPBUDDY_BROWSER=chrome` to use an installed Chrome instead.

The test checks system appearance, Live and Source editing, undo across views, note context menus, Trash and restore, checklists, rich blocks, page drawing, styling, rotation, drawing after scrolling, typing through the layer and reload. A failed assertion exits nonzero and saves a failure screenshot. The optional --trace flag saves additional checkpoint screenshots in target/smoke.

GPUI renders into a canvas. The test uses a fixed 1280 × 900 viewport at scale 1. When changing the layout, inspect the checkpoint screenshots and update the coordinate map in `smoke.cjs`. Assertions read the browser workspace and rendered pixels without injecting note or theme data.
