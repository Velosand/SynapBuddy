# SynapBuddy client

- Work on `main` and make local, focused commits as you go. The owner will announce the transition to feature branches and PRs. Publish only when asked. Run Git commands from this repository.
- This is the MIT client. It builds independently of the private service. Never add private code, parent-relative dependencies, deployment credentials or real user notebooks. Shared contracts and schemas belong here.
- Target native GPUI and browser WebAssembly together. Keep platform I/O behind storage adapters and document logic in the UI-independent Rust core. Local editing must work without sign-in or a service.
- Preserve user files. Keep Markdown source, comments, unknown blocks and unrecognized fields intact. Version persisted formats. Test round trips, external changes, failure recovery and migrations. Validate workspace-relative references. Never execute embedded code or auto-install extensions.
- Use semantic theme tokens and shared components. Default to the system appearance. Localize UI and accessibility strings in both Fluent catalogs. Keep storage keys, identifiers and content independent of the display language.
- Add a regression test for behavior changes. Run formatting, locked workspace tests, Clippy on native and Wasm, and the static web build per README. Exercise changes to input, themes or layout in real windows, including dark, light and compact layouts. Use isolated temporary data for smoke tests.
- Update the relevant format documentation and schemas together. Keep the README accurate about limitations and distinguish shipped features from plans. Review staged paths before each commit.
- Keep checks local. Do not enable GitHub Actions or add workflows unless the owner explicitly requests it.
