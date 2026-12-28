# Product and engineering direction

SynapBuddy is a local-first, programmable knowledge workspace for people and agents. The MIT client includes the editor, file formats, import and export, themes, localization, the CLI and MCP tools. A separate private project owns optional hosted infrastructure.

## Foundation milestones

1. **Open formats.** Use Markdown with a small SynapBuddy dialect. Ordinary text stays useful in external editors. Namespaced fences describe components using data. Documents never evaluate JSX, scripts or plugin code.
2. **Portable workspace.** Give workspaces, documents and addressable embeds stable identifiers. Store content separately from application state. Preserve old stores during migration. Keep search, backlinks and any future SQLite index rebuildable. Move large libraries to lazy loading, background writes and a browser store such as IndexedDB or OPFS before promising scale.
3. **Themes.** Start with system, light and dark. Support schema-checked partial JSON overrides for typography, semantic colors and density. Plan additional component overrides, syntax palettes, contrast feedback and a visual theme editor.
4. **Localization.** Start with English and Polish, plural-aware Fluent catalogs and fallback. Extend with locale-aware date, number and currency formatting, font coverage, layout expansion, bidirectional editing and explicit RTL testing.
5. **GPUI components.** Reuse controls, typography, focus, selection and surface styles across native and browser. Audit keyboard navigation and accessibility as each interaction grows.
6. **Application shell.** Provide navigation, note creation, settings, save feedback and recovery in a resizable workspace. Expand into tabs, multiple workspaces and detachable native windows.
7. **Editor.** Keep Live as the default editable preview and Source for exact Markdown access. Preserve source ranges so local changes leave unrelated content untouched. Grow toward block drag and drop, slash commands, persistent block references, columns, resize handles, embedded media and collaboration-aware undo.
8. **Structured content.** Start with editable tables, drawings and canvases. Evolve a dataset into multiple views with filters, grouping, Kanban, calendar, timeline, dashboards and charts. Add typed relations, formulas and automations carefully. Keep editable vector objects and semantic labels for diagrams. Reserve independent boards and portable archive packaging for later.

See the README for the implemented subset and test guide. The milestones describe direction, not a feature guarantee.

## Agents and plugins after the foundations

Expose versioned schemas with examples. The [CLI and MCP server](agents.md) share operations for search, reading and guarded changes. Future additions include table queries, backlinks, rendering and previews. Scope access by workspace and operation. Require expected revisions for changes, preview destructive edits and provide recovery. Large datasets should permit bounded queries and updates.

Design an explicit extension API for commands, views, panels, document blocks, table views, themes, translations, import/export, data sources and automations. Evaluate a capability-limited Wasm runtime on both targets. Preserve unsupported blocks even if the plugin is missing. Require explicit installation and grants. Keep the file format usable without a plugin marketplace.

## Cloud collaboration

The initial [protocol](cloud.md) uses [Yrs replicas](sync.md), WebSockets, authenticated personal and team workspaces, presence, history and attachments. Explore larger notebooks, collaboration-aware undo, viewer UI, stronger conflict recovery and optional end-to-end encryption before wider deployment. Keep cloud storage opt-in and local work available indefinitely offline.
