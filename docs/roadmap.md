# Product and engineering direction

SynapBuddy is a local-first, programmable knowledge workspace for people and agents. The MIT client includes the editor, file formats, import and export, themes, localization, and future extension SDK, CLI and agent integration. A separate private project owns optional hosted infrastructure.

## Foundation milestones

1. **Open formats.** Use Markdown with a small SynapBuddy dialect. Ordinary text stays useful in external editors. Namespaced fences describe components using data. Documents never evaluate JSX, scripts or plugin code.
2. **Portable workspace.** Give workspaces, documents and addressable embeds stable identifiers. Store content separately from application state. Preserve old stores during migration. Keep search, backlinks and any future SQLite index rebuildable. Move large libraries to lazy loading, background writes and a browser store such as IndexedDB or OPFS before promising scale.
3. **Themes.** Start with system, light and dark. Support schema-checked partial JSON overrides for typography, semantic colors and density. Plan additional component overrides, syntax palettes, contrast feedback and a visual theme editor.
4. **Localization.** Start with English and Polish, plural-aware Fluent catalogs and fallback. Extend with locale-aware date, number and currency formatting, font coverage, layout expansion, bidirectional editing and explicit RTL testing.
5. **GPUI components.** Reuse controls, typography, focus, selection and surface styles across native and browser. Audit keyboard navigation and accessibility as each interaction grows.
6. **Application shell.** Provide navigation, note creation, settings, save feedback and recovery in a resizable workspace. Expand into tabs, multiple workspaces and detachable native windows.
7. **Editor.** Combine reading, live Markdown and exact source access. Preserve source ranges so a local change leaves unrelated content untouched. Grow toward inline WYSIWYG editing, block drag and drop, slash commands, persistent block references, columns, resize handles, embedded media and collaboration-aware undo.
8. **Structured content.** Start with editable tables, drawings and canvases. Evolve a dataset into multiple views with filters, grouping, Kanban, calendar, timeline, dashboards and charts. Add typed relations, formulas and automations carefully. Keep editable vector objects and semantic labels for diagrams. Reserve independent boards and portable archive packaging for later.

See the README for the implemented subset and test guide. The milestones describe direction, not a feature guarantee.

## Agents and plugins after the foundations

Expose versioned schemas with examples. The future Rust CLI should reuse core operations for search, note creation, table queries, drawing and theme validation, and workspace checks. An optional local MCP server can expose the same operations, including targeted edits, backlinks, rendering and previews. Scope access by workspace and operation. Require expected revisions for changes, preview destructive edits and provide recovery. Large datasets should permit bounded queries and updates.

Design an explicit extension API for commands, views, panels, document blocks, table views, themes, translations, import/export, data sources and automations. Evaluate a capability-limited Wasm runtime on both targets. Preserve unsupported blocks even if the plugin is missing. Require explicit installation and grants. Keep the file format usable without a plugin marketplace.

## Hosted service sequence

Build the useful local product first. Before the editor is mature, validate two-device sync with offline divergent edits and conflict recovery. Choose the collaboration algorithm after testing this scenario with text, structured rows, vector edits, attachments and deleted documents. Define a public versioned contract and fixtures. Pin releases of that contract in private CI. Keep persistence and network formats separate.

Then work on hosted storage, account management, organizations, real-time collaboration, publishing, permissions, history, billing and subscriptions. The service enforces authorization, membership, storage quotas and entitlements. Test revoked access, expired plans, retries and reconnection. Moving local data into a hosted workspace requires user intent. Keep local work usable indefinitely offline.
