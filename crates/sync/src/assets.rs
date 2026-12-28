use crate::workspace::Key;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use synapbuddy_core::{
    markdown::valid_asset_stem,
    rich::{Asset, Body},
};

fn kind(path: &str) -> Result<&'static str> {
    for (dir, kind) in [
        ("drawings/", "drawing"),
        ("canvases/", "canvas"),
        ("data/", "table"),
    ] {
        if path
            .strip_prefix(dir)
            .and_then(|name| name.strip_suffix(&format!(".{kind}.json")))
            .is_some_and(valid_asset_stem)
        {
            return Ok(kind);
        }
    }
    bail!("Unsupported sync path {path}")
}

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Part {
    Metadata,
    Position(String, String),
    Property(String, String, String, Option<String>),
    Link(String, String),
}

pub(crate) fn read(fields: &mut BTreeMap<Key, Value>, path: &str, raw: &str) -> Result<()> {
    let asset = Asset::decode(kind(path)?, raw).with_context(|| format!("Invalid asset {path}"))?;
    let mut meta = serde_json::to_value(asset)?;
    let mut put = |part, value| {
        fields.insert(Key::Asset(path.to_owned(), part), value);
    };
    for name in ["columns", "rows", "strokes", "cards"] {
        let Some(items) = meta.get_mut(name).and_then(Value::as_array_mut) else {
            continue;
        };
        for (index, item) in items.drain(..).enumerate() {
            let id = item["id"].as_str().context("Missing object ID")?;
            put(Part::Position(name.into(), id.into()), json!(index));
            for (key, value) in item.as_object().context("Expected an object")? {
                let mut property = |sub, raw: &Value| {
                    put(
                        Part::Property(name.into(), id.into(), key.clone(), sub),
                        raw.clone(),
                    );
                };
                if let Some(children) = value.as_object() {
                    for (sub, child) in children {
                        // Default style properties shouldn't overwrite a peer's
                        // simultaneous first change to a different property.
                        if key == "style"
                            && match sub.as_str() {
                                "opacity" => child.as_f64() == Some(1.0),
                                "rotation" => child.as_f64() == Some(0.0),
                                "dashed" | "hatch" => child.as_bool() == Some(false),
                                _ => false,
                            }
                        {
                            continue;
                        }
                        property(Some(sub.clone()), child);
                    }
                } else {
                    property(None, value);
                }
            }
        }
    }
    if let Some(links) = meta.get_mut("links").and_then(Value::as_array_mut) {
        for (i, link) in links.drain(..).enumerate() {
            let [a, b]: [String; 2] = serde_json::from_value(link.clone())?;
            let endpoints = if a < b {
                Part::Link(a, b)
            } else {
                Part::Link(b, a)
            };
            put(endpoints, json!([i, link]));
        }
    }
    put(Part::Metadata, meta);
    Ok(())
}

#[derive(Default)]
struct Item {
    index: Option<u64>,
    properties: serde_json::Map<String, Value>,
}

#[derive(Default)]
pub(crate) struct Parts {
    meta: Option<Value>,
    items: BTreeMap<(String, String), Item>,
    links: Vec<(usize, Value)>,
}

impl Parts {
    pub fn insert(&mut self, part: &Part, value: &Value) -> Result<()> {
        match part {
            Part::Metadata => self.meta = Some(value.clone()),
            Part::Position(name, id) => {
                self.items
                    .entry((name.clone(), id.clone()))
                    .or_default()
                    .index = Some(value.as_u64().context("Invalid object position")?);
            }
            Part::Property(name, id, key, sub) => {
                let props = &mut self
                    .items
                    .entry((name.clone(), id.clone()))
                    .or_default()
                    .properties;
                if let Some(sub) = sub {
                    let child = props.entry(key).or_insert_with(|| json!({}));
                    child
                        .as_object_mut()
                        .context("Invalid nested property")?
                        .insert(sub.clone(), value.clone());
                } else {
                    props.insert(key.clone(), value.clone());
                }
            }
            Part::Link(_, _) => self.links.push(serde_json::from_value(value.clone())?),
        }
        Ok(())
    }

    pub fn render(mut self, path: &str) -> Result<Option<String>> {
        // A concurrent edit can leave a property in the map after its asset or
        // object was removed. Only the identity register establishes membership.
        let Some(mut meta) = self.meta else {
            return Ok(None);
        };
        let kind = kind(path)?;
        let mut ordered = BTreeMap::new();
        for ((name, id), item) in self.items {
            if item.properties.contains_key("id") {
                ordered.insert((name, item.index.unwrap_or(u64::MAX), id), item.properties);
            }
        }
        for ((name, _, id), mut props) in ordered {
            ensure!(
                props.get("id").and_then(Value::as_str) == Some(&id),
                "Mismatched object ID"
            );
            if name == "rows" {
                props.entry("values").or_insert_with(|| json!({}));
            }
            meta.get_mut(&name)
                .and_then(Value::as_array_mut)
                .context("Invalid asset collection")?
                .push(Value::Object(props));
        }
        if kind == "canvas" {
            self.links.sort_by_key(|(index, _)| *index);
            let links = meta
                .get_mut("links")
                .and_then(Value::as_array_mut)
                .context("Invalid canvas")?;
            links.extend(self.links.into_iter().map(|(_, link)| link));
        }
        let mut asset: Asset = serde_json::from_value(meta)?;
        remove_orphans(&mut asset);
        let raw = asset.encode();
        ensure!(
            Asset::decode(kind, &raw).is_some(),
            "Invalid merged asset {path}"
        );
        Ok(Some(raw))
    }
}

// Repair references created concurrently with the deletion of their target.
fn remove_orphans(asset: &mut Asset) {
    match &mut asset.body {
        Body::Drawing { strokes } => {
            let ids: HashSet<_> = strokes
                .iter()
                .filter(|s| s.bindable())
                .map(|s| s.id)
                .collect();
            for stroke in strokes {
                for (target, anchor) in stroke.bindings.iter_mut().zip(stroke.anchors.iter_mut()) {
                    if target.is_none_or(|id| !ids.contains(&id)) {
                        *target = None;
                        *anchor = None;
                    }
                }
            }
        }
        Body::Canvas(board) => {
            let ids: HashSet<_> = board.cards.iter().map(|c| c.id).collect();
            board
                .links
                .retain(|pair| pair.iter().all(|id| ids.contains(id)));
        }
        Body::Table(table) => {
            let ids: HashSet<_> = table.columns.iter().map(|c| &c.id).collect();
            for row in &mut table.rows {
                row.values.retain(|key, _| ids.contains(key));
            }
        }
    }
}
