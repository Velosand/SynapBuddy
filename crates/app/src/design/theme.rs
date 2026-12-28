use anyhow::{Context, Result, ensure};
use gpui::WindowAppearance;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const EXAMPLE: &str = include_str!("../../../../themes/example.theme.json");
const LIGHT: &str = include_str!("../../../../themes/synap-light.theme.json");
const DARK: &str = include_str!("../../../../themes/synap-dark.theme.json");

#[derive(Default, Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
    Custom,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub bg: u32,
    pub surface: u32,
    pub raised: u32,
    pub hover: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub border: u32,
    pub selected: u32,
    pub selection: u32,
    pub danger: u32,
    pub success: u32,
    pub radius: f32,
    pub gap: f32,
    pub ui_size: f32,
    pub editor_size: f32,
    pub line_height: f32,
    pub editor_font: String,
    pub ui_font: String,
    pub sidebar_width: f32,
    pub editor_width: f32,
}

impl Theme {
    pub fn resolve(mode: Mode, system: WindowAppearance, custom: &str) -> Result<Self> {
        let dark = matches!(
            system,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let system_base = if dark { DARK } else { LIGHT };
        let data = match mode {
            Mode::Light => serde_json::from_str(LIGHT)?,
            Mode::Dark => serde_json::from_str(DARK)?,
            Mode::System => serde_json::from_str(system_base)?,
            Mode::Custom => {
                let mut overlay: Value = serde_json::from_str(custom)?;
                ensure!(overlay["version"] == 1, "version = 1");
                ensure!(
                    overlay["name"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty()),
                    "name"
                );
                let fields = overlay.as_object_mut().context("theme")?;
                let base = match fields.remove("extends") {
                    None => system_base,
                    Some(Value::String(s)) if s == "system" => system_base,
                    Some(Value::String(s)) if s == "synap-light" => LIGHT,
                    Some(Value::String(s)) if s == "synap-dark" => DARK,
                    _ => anyhow::bail!("extends"),
                };
                if let Some(schema) = fields.remove("$schema") {
                    ensure!(schema.is_string(), "$schema");
                }
                let mut data = serde_json::from_str(base)?;
                merge(&mut data, overlay)?;
                data
            }
        };
        let colors = &data["colors"];
        let color = |key: &str| -> Result<u32> {
            let code = colors[key]
                .as_str()
                .and_then(|v| v.strip_prefix('#'))
                .context(key.to_owned())?;
            ensure!(
                code.len() == 6 && code.bytes().all(|b| b.is_ascii_hexdigit()),
                "colors.{key}"
            );
            Ok(u32::from_str_radix(code, 16)?)
        };
        let font = |key: &str| -> Result<String> {
            let value = data["typography"][key].as_str().context(key.to_owned())?;
            ensure!(
                !value.trim().is_empty() && value.chars().count() <= 100,
                "typography.{key}"
            );
            Ok(value.to_owned())
        };
        let size = |group: &str, key: &str, min: f64, max: f64| -> Result<f32> {
            let value = data[group][key].as_f64().context(key.to_owned())?;
            ensure!((min..=max).contains(&value), "{group}.{key} ({min}–{max})");
            Ok(value as f32)
        };
        let editor_size = size("typography", "editorSize", 12., 36.)?;
        Ok(Self {
            bg: color("background")?,
            surface: color("surface")?,
            raised: color("raised")?,
            hover: color("hover")?,
            ink: color("text")?,
            muted: color("muted")?,
            accent: color("accent")?,
            on_accent: color("onAccent")?,
            border: color("border")?,
            selected: color("selected")?,
            selection: color("selection")?,
            danger: color("danger")?,
            success: color("success")?,
            radius: size("layout", "borderRadius", 0., 24.)?,
            gap: 8. * size("layout", "spacingScale", 0.6, 1.6)?,
            sidebar_width: size("layout", "sidebarWidth", 200., 420.)?,
            editor_width: size("layout", "editorMaxWidth", 400., 1800.)?,
            editor_font: font("editorFont")?,
            ui_font: font("interfaceFont")?,
            ui_size: size("typography", "interfaceSize", 12., 20.)?,
            editor_size,
            line_height: editor_size * size("typography", "lineHeight", 1.15, 2.4)?,
        })
    }
}

/// Only keys in the built-in theme can be overridden. Never resolve external references.
fn merge(base: &mut Value, overlay: Value) -> Result<()> {
    match (base, overlay) {
        (Value::Object(target), Value::Object(fields)) => {
            for (key, value) in fields {
                merge(target.get_mut(&key).with_context(|| key.clone())?, value)?;
            }
        }
        (slot @ Value::String(_), value @ Value::String(_))
        | (slot @ Value::Number(_), value @ Value::Number(_)) => *slot = value,
        _ => anyhow::bail!("theme value type"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use WindowAppearance::{Dark, Light, VibrantDark};

    #[test]
    fn system_follows_appearance_and_user_overrides_win() {
        let light = Theme::resolve(Mode::System, Light, "").unwrap();
        let dark = Theme::resolve(Mode::System, VibrantDark, "").unwrap();
        assert_ne!(light.bg, dark.bg);
        assert_eq!(Theme::resolve(Mode::Light, Dark, "").unwrap().bg, light.bg);
        assert_eq!(
            Theme::resolve(Mode::Custom, Light, EXAMPLE).unwrap().bg,
            0x14201e
        );
        let overlay = r#"{"version":1,"name":"X","layout":{"spacingScale":1.5}}"#;
        let custom = Theme::resolve(Mode::Custom, Dark, overlay).unwrap();
        assert_eq!(custom.bg, dark.bg);
        assert_eq!(custom.gap, 12.);
    }

    #[test]
    fn reject_invalid_theme_overrides() {
        for value in [
            EXAMPLE.replace("editorSize", "typo"),
            EXAMPLE.replace("#14201E", "invalid"),
            EXAMPLE.replace("18", "800"),
            EXAMPLE.replace("synap-dark", "external"),
            EXAMPLE.replace("version", "v"),
        ] {
            assert!(Theme::resolve(Mode::Custom, Light, &value).is_err());
        }
    }
}
