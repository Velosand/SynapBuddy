# Foundation test guide

Use a fresh directory or a disposable browser profile. Leave your primary notes alone during data recovery tests. The desktop path and browser origin are visible in Settings.

1. **Workspace.** Create two notes, type a heading with Polish characters, paste several paragraphs and switch between them. Search for text in the body, clear the filter and restart. Expect the active note and text to survive.
2. **Markdown.** Verify that new and existing notes open in Live. Select a word, toggle bold or italic and check the delimiters in Source. Undo there and redo in Live. Edit a heading, try a checklist, then select across paragraphs. Check that the component references in Source stay intact. Try an unknown plugin fence and verify its original text survives unrelated edits.
3. **Table.** Insert a table and edit a header, text, number and checkbox. Try an invalid number, correct it and add a column. Undo and reopen. Check that the corresponding JSON changed while the Markdown reference stayed stable.
4. **Drawing and canvas.** Use two pen colors. Add a rectangle, ellipse, arrow and text label. Select, drag, resize and recolor an object. Delete it and test undo and redo. Move and rename canvas cards, toggle a connection, resize the window and restart. Confirm saved positions and strokes.
5. **Appearance.** Start in System mode. Change the OS or browser color preference while the app is open. Try locked Light and Dark. Paste a theme override in Settings. Invalid JSON should leave the prior theme usable. Apply the bundled example, reopen and switch back to System.
6. **Language and layout.** Switch to Polish. Check notes with one, two and five words. Resize below the sidebar breakpoint and use the panel button to navigate. Language changes must leave existing note text untouched.
7. **Transfer.** Export, copy the JSON and import into a separate browser profile or desktop directory. Verify the documents, active selection and components. Repeat the import to check deduplication. Change a destination document and confirm an import with conflicting content fails.
8. **External changes.** Close the desktop app and make a backup. Reopen, edit a test file externally, then use Settings → Reload. Repeat with a conflicting in-app edit before reloading. The external version should remain intact. Copy unsaved work before closing or resolving conflicts.

9. **Sidebar actions.** Right-click a note other than the active one. Rename it, use the three-dot menu to duplicate it, and change a drawing in the copy. Ensure the original did not change. Move a note to Trash, restart, restore and verify its content.

The [browser smoke test](../web/tests/README.md) automates a subset of this list. Local Rust tests cover model and format validation, migration, stale writes and input logic.
