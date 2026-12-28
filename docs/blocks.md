# Rich blocks in SynapBuddy Markdown

A note contains a small, top-level fenced JSON reference. Its editable content lives in a separate UTF-8 JSON file in the same workspace. Changing a cell, line or card updates that file and leaves the Markdown source alone. All examples below use format version 1.

````markdown
## Sprint

```synap:table
{"version":1,"id":"sprint-view","source":"data/sprint.table.json"}
```

```synap:drawing
{"version":1,"id":"flow-sketch","source":"drawings/flow.drawing.json"}
```

```synap:canvas
{"version":1,"id":"ideas-view","source":"canvases/ideas.canvas.json"}
```
````

- A reference has a nonempty block ID and a path relative to the workspace root. Give each occurrence its own ID. The sidecar has its own persistent UUID. Keep both identities when updating content.
- Use a single filename after the required directory. Use letters, digits, hyphens and underscores in the stem, up to 160 UTF-8 bytes. Avoid Windows device names. URLs, traversal and arbitrary nested paths are unsupported.
- The optional sidecar `$schema` string is metadata for external tools. SynapBuddy never downloads or executes anything from it. Match `kind` and `version` exactly. Unknown fields, malformed values and unsupported versions make an asset noneditable. Keep the original file for a compatible client.
- Validate the JSON against its schema and apply the additional identity and relationship checks below. The [Rust implementation](../crates/core/src/rich.rs) is shared by the desktop and browser builds. Valid sidecars are pretty-printed on edit, so JSON whitespace and property order can change.

## Tables

[Table schema](../schemas/table-v1.json)

```json
{
  "version": 1,
  "kind": "table",
  "id": "fd108464-85e9-4bfe-bdb2-a31372be9edf",
  "columns": [
    {"id":"task","name":"Task","type":"text"},
    {"id":"hours","name":"Hours","type":"number"},
    {"id":"done","name":"Done","type":"checkbox"}
  ],
  "rows": [
    {
      "id": "a6832f13-71cf-4056-81c6-bc345ab61209",
      "values": {"task":"Review the design","hours":2.5,"done":false}
    }
  ]
}
```

Keep at least one column. Column IDs are unique nonempty strings. Rows have unique UUIDs. Values use column IDs, so renaming a header preserves the data. Use JSON strings, numbers and booleans according to the column type. Omit an unset value. An unset checkbox displays as unchecked. Row and column order follow the arrays.

Click a header to rename or remove it. Select a cell to edit it, or click a checkbox to toggle it. Use **Done** or Enter to apply an edit, Escape to cancel, and Shift+Enter for another line of text. Numbers use JSON notation with a decimal point. Invalid numbers keep the previous value. Use the toolbar to add rows and columns. The × at a row's end removes it.

## Drawings

[Drawing schema](../schemas/drawing-v1.json)

```json
{
  "version": 1,
  "kind": "drawing",
  "id": "b52f8cf9-3d4b-47bd-861b-5db66bed9e15",
  "strokes": [
    {
      "id": "a9471226-ecf3-4f4f-9ab4-c7f37ea61de3",
      "color": "#7756E8",
      "width": 3,
      "points": [[0.10,0.65],[0.35,0.35],[0.52,0.72],[0.86,0.22]]
    }
  ]
}
```

Choose a swatch, then drag to draw. A click places a dot. Each stroke has a unique UUID, a six-digit RGB color and a width of 0.5 to 64 logical pixels. Each point is an `[x,y]` pair in the inclusive range 0 to 1 from the top left. The drawing scales to the available panel width. Strokes paint in array order. A drag saves as one edit on release. **Clear** removes every stroke.

## Canvases

[Canvas schema](../schemas/canvas-v1.json)

```json
{
  "version": 1,
  "kind": "canvas",
  "id": "52de5ceb-93bb-4484-b9f2-27aa9a5843c0",
  "cards": [
    {"id":"47726786-f7e5-4ba2-a8c0-4025cb07156f","text":"Collect","x":0.1,"y":0.2},
    {"id":"99b6bb1c-e5fc-4972-9388-4794b5255a4a","text":"Review","x":0.8,"y":0.7}
  ],
  "links": [
    ["47726786-f7e5-4ba2-a8c0-4025cb07156f","99b6bb1c-e5fc-4972-9388-4794b5255a4a"]
  ]
}
```

Drag a card to move it. Double-click or select **Edit** to change its text. Select a card, choose **Connect**, and select another card to add a connector. Repeat to disconnect. Removing a card also removes its links.

Each card has a unique UUID. The `x` and `y` coordinates run from 0 to 1 across the available travel of a card, so a value of 1 places its far edge flush with the panel. Links are undirected pairs of distinct existing IDs, with no duplicates.

## Scope

These are small, interactive local datasets, freehand drawings and bounded boards. The view retains up to 16 undo steps per block instance in memory. Commit text with **Done** before closing. Save a copy before making large external changes. Version 1 has no formulas, alternate database views, shape recognition, infinite scrolling canvas, cloud conflict merging or persistent block history.
