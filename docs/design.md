# Theme and language

The workspace starts in System mode. GPUI observes the current OS or browser color preference and refreshes the window on changes. Light and Dark lock the appearance. Custom reads the saved JSON theme. Language is independent and defaults to English. Both choices persist in `.synap/settings.json`. These files stay local during content transfers.

## Create a theme

Use Settings → Edit theme JSON. Paste the contents of [the example](../themes/example.theme.json) or supply a partial override. Apply validates and stores the result in `.synap/themes/custom.theme.json`. After editing the file in another tool use Reload in Settings. Syntax errors, unknown fields, wrong types and out-of-range values are rejected. A broken theme should still allow access to the notebook using the built-in appearance.

```json
{
  "version": 1,
  "name": "Comfort",
  "extends": "system",
  "typography": { "editorSize": 20, "lineHeight": 1.7 },
  "layout": { "spacingScale": 1.1 }
}
```

See the [theme schema](../schemas/theme-v1.json), [settings schema](../schemas/settings-v1.json), [light base](../themes/synap-light.theme.json) and [dark base](../themes/synap-dark.theme.json). Inheritance defaults to system. The app only resolves built-in bases. Colors are six-digit RGB strings. Use matching accent and onAccent values, and check legibility in both appearances. A theme cannot load scripts, fonts or files. Use fonts available on the target device. IBM Plex Sans is bundled on both targets.

## Add a control or translation

Use the design module's row, column, button, icon and control helpers. Resolve colors, spacing and typography from the current theme at render time. Keep user-owned content and drawing ink independent from subsequent theme changes.

Add the same message identifier to both [English](../locales/en-US.ftl) and [Polish](../locales/pl-PL.ftl) catalogs. Use Fluent selectors for quantities and complete phrases for translation. Translate displayed labels and accessible names. Keep document IDs, schema keys and user-entered text unchanged. The English catalog supplies a fallback. Underlying platform and file diagnostics may still use the language of their producer.
