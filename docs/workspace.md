# Workspace format v1

A workspace is an ordered set of Markdown documents plus referenced structured content. The [core model](../crates/core/src/notebook.rs) assigns UUIDs. The [storage adapters](../crates/app/src/storage.rs) keep the same logical paths on both targets. All files are UTF-8 text.

~~~text
.synap/workspace.json
.synap/settings.json
.synap/themes/custom.theme.json
Notes/49b132b0-e395-4ad0-9bb4-3551509ddeae.md
drawings/page-49b132b0-e395-4ad0-9bb4-3551509ddeae.drawing.json
data/roadmap.table.json
drawings/architecture.drawing.json
canvases/ideas.canvas.json
~~~

Desktop uses the OS local application data directory or `SYNAPBUDDY_DATA_DIR`. The browser prefixes each relative path with `synapbuddy.v2/` in localStorage. For example, the manifest key is `synapbuddy.v2/.synap/workspace.json`. Keep the same browser profile and origin, including the port. Browser and desktop stores are independent. Treat both as plaintext and keep backups. Browser storage has quotas and can be cleared by site-data removal.

## Manifest

~~~json
{
  "version": 1,
  "id": "fdc016f4-ea66-4cb0-b473-9f0663f40df8",
  "active": "49b132b0-e395-4ad0-9bb4-3551509ddeae",
  "notes": ["49b132b0-e395-4ad0-9bb4-3551509ddeae"]
}
~~~

The [manifest schema](../schemas/workspace-v1.json) describes a workspace ID, a nonempty array of unique document IDs in creation order, and the active document ID. The active ID must appear in the array. Use the lowercase hyphenated representation of UUIDs. Users can change a title without breaking references because filenames follow document IDs. The manifest determines membership. Dropping an unlisted Markdown file into `Notes/` does not add it.

## Note actions and trash

Right-click a note or use its three-dot button. Rename edits the first Markdown heading if it starts the note. For notes beginning with prose or other content it inserts a heading so the body remains intact. F2 renames the open note. Copy Markdown takes the body without the managed header. Duplicate creates a new note with fresh IDs and independent copies of all recognized structured files. Multiple references to the same asset still share one copy within the duplicate. Unknown extension payloads remain unchanged.

Move to trash moves the ID from `notes` to an optional `trash` array in the manifest, oldest removal first. The arrays must be disjoint. The Markdown and all attachments stay in place. If no active notes remain, the app creates a blank one. Trash in the sidebar lists the most recently removed notes first. Restore brings the original ID and file back, without changing its text or revision. There is no permanent delete command. Back up the entire workspace directory to include trashed notes. The older client cannot open manifests with a trash field.

## Documents

~~~markdown
---
id: 49b132b0-e395-4ad0-9bb4-3551509ddeae
revision: 3
tags: [design, project]
---

# Product brief

Review the release schedule.
~~~

SynapBuddy manages a small front matter envelope outside the editable Markdown body. Use unquoted `id` and `revision` on their own lines at column zero. The first is a non-nil UUID matching the filename. The second is a positive decimal integer up to 9,007,199,254,740,991. Its initial value is 1. Body changes increment it, including undo and redo. Selection and rich sidecar changes leave it alone. A revision is local metadata, not a conflict-resolution algorithm.

Additional header lines, indentation and comments are opaque. The app preserves them when editing the body. The first nonblank line supplies a display title, stripping an initial heading marker. A blank note uses a localized placeholder. A listed file with no front matter inherits its ID from the manifest and gains the managed header on its next edit. Invalid, duplicated or mismatched identity fields stop loading. Correct the file before reopening.

## Page drawings

A note may own one page drawing at `drawings/page-<note-uuid>.drawing.json`. Its name follows the lowercase document UUID. The file contains a [versioned drawing](../schemas/drawing-v1.json) with its own asset UUID. A note without this file has an empty drawing layer. Editing that layer does not change the Markdown body or its revision.

The page path is implicit. Do not insert it as a Markdown fence. SynapBuddy reserves these names, including case aliases, to prevent a second editor from writing through an inline reference. Continue using ordinary names such as `drawings/architecture.drawing.json` for independent inline drawings. If an older inline drawing uses a reserved name, back up the workspace, close the app, and move that file to an ordinary name while updating its references.

Duplicating a note creates an independent page drawing with a fresh asset UUID. Moving the note to Trash leaves the file in place, and restoring the original note restores its association. Copy Markdown copies only the body. Use the workspace bundle or back up both files to keep the drawing.

## External tools

1. Read the manifest and the exact source of the target document. Preserve unrecognized metadata, block fences and unrelated content.
2. Update the intended range and increment the revision. Recheck the file immediately before replacing it. On a conflict, keep both edits and reconcile them explicitly.
3. For a new document, generate a fresh UUID, write `Notes/<uuid>.md` first, then append its ID to `notes`. For a rich embed, write its validated asset before adding the reference. Keep an existing active selection unless intentionally changing it.
4. The app checks for external edits about once a second. Use Reload to force a refresh. Save any in-memory work first. Reload replaces the in-memory view with the current files.

Use workspace-relative references with forward slashes. The accepted asset stems contain letters, numbers, underscores or hyphens, up to 160 UTF-8 bytes. Avoid Windows device names and names differing only in case. Nested paths, absolute paths and symlinks are unsupported. Rich sidecar formats have dedicated [table](../schemas/table-v1.json), [drawing](../schemas/drawing-v1.json) and [canvas](../schemas/canvas-v1.json) schemas. Theme and language choices are [local settings](design.md).

## Transfer between stores

The [JSON bundle](../schemas/workspace-bundle-v1.json) contains `version` 1, `active`, an ordered `documents` array of complete Markdown strings and an `assets` object mapping each referenced rich path and each included document's optional page drawing path to its original JSON string. Export includes **all active documents**. It excludes trash, local preferences, themes, unattached files, the source workspace ID and arbitrary external media. Restore existing trashed IDs before importing documents with those IDs. Treat copied bundles as private, including on shared clipboards.

Import adds documents to the destination workspace and selects the imported active document. Identical IDs with identical contents are reused. Conflicting documents or assets, invalid supported rich content, missing references, duplicate IDs and extra asset entries reject the bundle before writing. Unknown fences stay as Markdown. Files used by unrecognized plugins do not travel automatically. Transfer is a one-time copy. Changes after transfer do not synchronize.

## Persistence and recovery

- On first launch without a manifest, an existing `notebook.json` or browser key `synapbuddy.notebook` is converted to separate documents with fresh UUIDs. The legacy snapshot remains untouched. Reopening uses the new manifest. Retain the old snapshot until the migration is verified.
- Text edits rewrite only changed documents. Creation and selection update the manifest. Each sidecar is independent. The current implementation reads all documents at startup and performs synchronous writes. It targets small workspaces.
- Desktop holds `desktop.lock` per open workspace, takes the advisory `notebook.lock` for file operations alongside CLI/MCP and writes via temporary files in the same directory. Browser users should edit in one tab. Writes compare previous contents to detect stale edits. A separate process or tab can still race a write between comparison and replacement.
- Multi-file changes publish the manifest last. An interruption or quota failure may leave unlisted files. Back up the entire workspace before recovery. Resolve the storage problem and retry an interrupted import with the same bundle. Existing identical files can be reused. Restore a missing manifest from a backup before reopening an established workspace.
