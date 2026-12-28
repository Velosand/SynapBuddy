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
    },
    {
      "id": "4934383e-83c9-4ebe-9ccf-80497dede2fb",
      "shape": "rectangle",
      "color": "#138A7B",
      "style": { "fill": "#BCE8DC", "opacity": 0.85, "hatch": true, "rotation": 0.12 },
      "width": 3,
      "points": [[0.1,0.1],[0.42,0.36]]
    },
    {
      "id": "35b39465-f144-49de-af9a-c330524af665",
      "shape": "text",
      "text": "Release",
      "color": "#138A7B",
      "width": 3,
      "points": [[0.16,0.18],[0.4,0.35]]
    },
    {
      "id": "5133c994-7ad7-4759-a903-56ce814a0a9e",
      "shape": "arrow",
      "color": "#138A7B",
      "width": 1.5,
      "points": [[0.44,0.23],[0.7,0.23]]
    }
  ]
}
```

Choose the pencil in the Live view rail to draw directly on the note. Click Properties to hide or reopen the inspector. Use the + swatches to enter a six-digit hexadecimal color. Done or the text tool returns to typing. On a page with existing artwork the first tool is Select. Previous embedded drawings keep their own surface. Choose a tool, color and stroke weight, then drag. Press and drag to size shapes and connectors from the pointer. A click without dragging leaves no shape. The pen can still place a dot. Hold Shift while drawing to constrain proportions or snap a line to 45-degree increments. For a label, click its location, type your text and confirm with Enter or **Done**. Hover over the tool icons for their names.

Use the pointer to select or drag an object. Drag a corner or edge to resize it, including a freehand path. The detached round handle rotates shapes and paths. Drag either endpoint of a line or arrow to resize and turn it. Labels stay upright and their font scales with box height. Double-click a label in selection mode to edit it. Change stroke color, width, opacity, dash style or closed-shape fill with an object selected. Unselected tools retain their current style for the next object.

Double-click a rectangle, ellipse, diamond, line or arrow with the selection tool to type directly on the object. Enter or clicking the drawing commits the label. Escape cancels. Clear the text and press Enter to remove a label. Shape labels stay centered and connector labels follow the midpoint.

Start or finish a line or arrow inside or within 12 logical pixels of a rectangle, diamond or ellipse to bind that endpoint. Start or release near the outline for a fixed attachment. Starting or ending deep inside a shape chooses an automatic facing edge. While dragging, a highlight shows the bound target. Drag an endpoint along the outline to pin it at the nearest point. Hold Ctrl or Command while dragging to bypass snapping. Drag an endpoint onto another shape to rebind it or into empty space to detach. Moving or nudging the entire connector detaches both ends. Removing a target leaves its endpoint in place. Undo restores the previous bindings. The optional JSON field `bindings` is an ordered pair of target UUIDs or nulls, scoped to a single drawing. Both ends cannot target the same object. Unbound connectors omit the field. The optional pair `anchors` holds normalized [x,y] positions relative to the unrotated bounds of each target. A null anchor on a bound endpoint retains automatic routing. Older drawings without anchors use automatic routing. The optional `text` field holds the label on any non-pen object.

With drawing focus, use V for selection, P for pen, R for rectangle, O for ellipse, D for diamond, L for line, A for arrow and T for text. Arrow keys move a selection one pixel or ten with Shift. Ctrl/Cmd+D duplicates it. Use [ and ] to move one layer at a time, or hold Shift to move to an extreme. Delete removes a selection. Escape cancels a drag or deselects. Ctrl/Cmd+Z and Ctrl/Cmd+Shift+Z undo and redo. Browser shortcuts may take precedence.

The ordered `strokes` array holds vector objects with unique UUIDs, a six-digit RGB color and a width of 0.5 to 64 logical pixels. Coordinates are normalized `[x,y]` pairs from the top left, in the inclusive range 0 to 1. The horizontal reference is the available drawing width. Page drawings use a fixed vertical reference of 10,000 logical pixels, so `y = 0.056` means 560 pixels from the surface origin. Embedded drawings use their panel height. Text paints over the linework. Each drag saves as one edit on release. Older clients that do not understand shape or style fields leave those files read-only.

The optional `style` object accepts partial overrides. Omit it for legacy defaults. `fill` is a six-digit RGB color such as `#138A7B`, or null for transparent. `hatch` enables diagonal shading for fills. `dashed` enables broken outlines and paths. Both flags default to false. `opacity` ranges from 0 to 1 and defaults to 1. `rotation` is clockwise radians about the unrotated bounds center, default 0. Rotation applies to rectangles, ellipses, diamonds and freehand paths. The original points stay unrotated.

| Optional `shape` | `points` | Behavior |
|---|---|---|
| omitted or `pen` | One or more | Freehand path. Existing pen-only files keep their original representation. |
| `line` or `arrow` | Exactly two | Start and end. The arrowhead sits at the second point. |
| `rectangle`, `ellipse`, `diamond` | Exactly two | Opposite corners of the bounding box. |
| `text` | Exactly two | Opposite corners of the label box. Store the label in the `text` field. |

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

These are local datasets, vector drawings and bounded boards. Commit text with **Done** before closing. Save a copy before making large external changes. Version 1 has no formulas, alternate database views, shape recognition, infinite scrolling canvas, cloud conflict merging or persistent block history.
