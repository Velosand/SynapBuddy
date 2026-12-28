# SynapBuddy Markdown v1

Keep documents as UTF-8 `.md` files. The [workspace adapter](workspace.md) owns the front matter containing the document ID, revision and any additional metadata. The [parser](../crates/core/src/markdown.rs) operates on the body. The body is the source of truth. Display text deliberately omits formatting punctuation.

## Example document

````markdown
---
id: 794cb4ce-d6ab-4392-9f37-4b4513a9399f
revision: 1
tags: [design, prototype]
---

# Redesign the onboarding flow

Read [[Research]] and **agree on the first action**.

- [x] Watch the interviews
- [ ] Sketch a welcome screen

:::callout{title="Decision"}
Keep the first session offline.
:::

```synap:table
{"id":"ccaf5004-dde9-4c7f-9f7d-04b4da9ee371","source":"data/tasks.table.json","version":1}
```

```synap:drawing
{"id":"8e677b94-caad-4644-ad23-1416285d31ce","source":"drawings/map.drawing.json","version":1}
```

```synap:canvas
{"id":"014e4a7c-5233-45a6-bc13-701694c47530","source":"canvases/story.canvas.json","version":1}
```
````

The example assumes the three [structured files](blocks.md) exist. A Markdown reader without SynapBuddy support can still show the references as code.

## Syntax and compatibility

Use CommonMark for paragraphs, headings, lists, quotes, links, emphasis, code and dividers. The parser also recognizes pipe tables, task markers, strikethrough, wiki links, GFM alerts and explicit callouts. Use `:::callout` or `:::callout{title="…"}` as a standalone opener and `:::` as the closing line. Separate directives from surrounding paragraphs with blank lines. Explicit callouts show their body as plain text and may include a title. HTML and unknown extension blocks remain inert. The reading view is a projection with basic formatting. It does not evaluate expressions, fetch resources or run scripts.

An interactive reference uses a **closed top-level code fence** with the exact info string `synap:table`, `synap:drawing` or `synap:canvas` and a single [embed JSON object](../schemas/embed-v1.json). Both backtick and tilde fences work. Indented code, nested examples in longer code fences and incomplete references cannot activate a component. Copy unknown fields and plugin payloads unchanged.

- `id` identifies this occurrence of the embed. Generate a fresh UUID on insertion and preserve it when moving an existing block. Its identity is separate from the structured file's own ID.
- `version` defaults to the integer `1`. Unsupported versions display as source.
- `source` is relative to the workspace root, irrespective of the note's location. Use one of `data/<name>.table.json`, `drawings/<name>.drawing.json` or `canvases/<name>.canvas.json`, matching the fence type. The stem permits Unicode alphanumerics, underscores and hyphens up to 160 UTF-8 bytes. Use simple ASCII names for portability. Device names, additional path segments, URLs and traversal are forbidden. The Rust validator additionally checks device names, byte length and agreement with the fence.

## Source-preserving editing

Live presents one editable page with inline formatting, headings, lists, clickable task markers, quotes and embedded components. Markdown punctuation for supported styles is hidden. Incomplete syntax, some complex nesting, pipe tables, HTML and unsupported extensions can still show literal text. Source shows the same body with syntax highlighting, including exact delimiters and structured references. Use Source for precise edits to unusual Markdown or links. The metadata envelope stays outside the editor.

`Block.range` is a half-open UTF-8 byte range into the original body. It excludes the trailing line break. Whitespace or link definitions may sit between ranges. `Block.spans` instead index `Block.text`. Use `live_spans` when styling original text. Never reconstruct Markdown by concatenating block text.

For external edits, read the current file, confirm the expected revision and preserve unrelated bytes. Splice only the requested range and reparse after each change, or apply non-overlapping edits from highest offset to lowest. Avoid simultaneous writers. Removing a reference should leave the linked file alone because other documents may use it.

Double-click selects a word and triple-click selects the visible line. Use Ctrl on Windows/Linux or Command on macOS with B for bold, I for italic, K for a link and E for inline code. In Live, select a label before adding a URL. Enter confirms, Escape cancels, and applying an empty address removes a simple inline link. Browser-reserved shortcuts may take precedence. Z undoes, Shift+Z or Y redoes. The shared editor history holds up to 256 source edits. Switching documents clears it. Structured components have independent, in-memory history.
