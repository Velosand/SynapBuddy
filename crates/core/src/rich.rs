//! Versioned, inert data for SBM references. Rendering and file I/O live in the app.
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Asset {
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u32,
    pub id: Uuid,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Body {
    Table(Table),
    Drawing { strokes: Vec<Stroke> },
    Canvas(Board),
}

impl Asset {
    pub fn new(body: Body) -> Self {
        Self {
            version: 1,
            schema: None,
            id: Uuid::new_v4(),
            body,
        }
    }

    /// Only recognized, consistent files are editable. Leave everything else untouched.
    pub fn decode(kind: &str, data: &str) -> Option<Self> {
        let asset: Self = serde_json::from_str(data).ok()?;
        if asset.version != 1 {
            return None;
        }
        let valid = match (&asset.body, kind) {
            (Body::Table(table), "table") => table.valid(),
            (Body::Drawing { strokes }, "drawing") => {
                let mut ids = HashSet::new();
                let targets: HashSet<_> = strokes
                    .iter()
                    .filter(|s| s.bindable())
                    .map(|s| s.id)
                    .collect();
                strokes.iter().all(|s| {
                    ids.insert(s.id)
                        && s.valid()
                        && s.anchors.iter().zip(s.bindings).all(|(anchor, id)| {
                            anchor.is_none_or(|[x, y]| id.is_some() && unit(x) && unit(y))
                        })
                        && s.bindings
                            .iter()
                            .flatten()
                            .all(|id| s.connector() && targets.contains(id))
                        && (s.bindings[0].is_none() || s.bindings[0] != s.bindings[1])
                })
            }
            (Body::Canvas(board), "canvas") => board.valid(),
            _ => false,
        };
        valid.then_some(asset)
    }

    pub fn encode(&self) -> String {
        // All fields use JSON scalars or string keys.
        serde_json::to_string_pretty(self).expect("serializable block data") + "\n"
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ColumnKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnKind {
    Text,
    Number,
    Checkbox,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub id: Uuid,
    pub values: BTreeMap<String, Cell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cell {
    Text(String),
    Number(Number),
    Checkbox(bool),
}

impl Cell {
    pub fn display(&self) -> String {
        match self {
            Self::Text(value) => value.clone(),
            Self::Number(value) => value.to_string(),
            Self::Checkbox(value) => value.to_string(),
        }
    }
}

impl Table {
    fn valid(&self) -> bool {
        let mut keys = BTreeMap::new();
        let mut ids = HashSet::new();
        !self.columns.is_empty()
            && self.columns.iter().all(|column| {
                !column.id.is_empty() && keys.insert(&column.id, column.kind).is_none()
            })
            && self.rows.iter().all(|row| {
                ids.insert(row.id)
                    && row.values.iter().all(|(id, cell)| {
                        matches!(
                            (keys.get(id), cell),
                            (Some(ColumnKind::Text), Cell::Text(_))
                                | (Some(ColumnKind::Number), Cell::Number(_))
                                | (Some(ColumnKind::Checkbox), Cell::Checkbox(_))
                        )
                    })
            })
    }

    pub fn add_row(&mut self) {
        self.rows.push(Row {
            id: Uuid::new_v4(),
            values: BTreeMap::new(),
        });
    }

    pub fn add_column(&mut self, kind: ColumnKind, name: String) {
        self.columns.push(Column {
            id: Uuid::new_v4().to_string(),
            name,
            kind,
        });
    }

    /// Empty input unsets a cell. On invalid input keep the previous value.
    pub fn set_cell(&mut self, row: usize, column: usize, input: &str) -> bool {
        let (Some(row), Some(column)) = (self.rows.get_mut(row), self.columns.get(column)) else {
            return false;
        };
        if input.is_empty() {
            row.values.remove(&column.id);
            return true;
        }
        let value = match column.kind {
            ColumnKind::Text => Cell::Text(input.to_owned()),
            ColumnKind::Number => match input.trim().parse::<Number>() {
                Ok(number) => Cell::Number(number),
                Err(_) => return false,
            },
            ColumnKind::Checkbox => match input.parse::<bool>() {
                Ok(checked) => Cell::Checkbox(checked),
                Err(_) => return false,
            },
        };
        row.values.insert(column.id.clone(), value);
        true
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[default]
    Pen,
    Rectangle,
    Ellipse,
    Diamond,
    Line,
    Arrow,
    Text,
}

impl Shape {
    fn is_pen(&self) -> bool {
        *self == Self::Pen
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    #[serde(default, skip_serializing_if = "unbound")]
    pub bindings: [Option<Uuid>; 2],
    #[serde(default, skip_serializing_if = "automatic")]
    pub anchors: [Option<[f32; 2]>; 2],
    pub id: Uuid,
    /// Omitted for freehand strokes to keep existing files compatible.
    #[serde(default, skip_serializing_if = "Shape::is_pen")]
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    pub color: String,
    pub width: f32,
    pub points: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "StrokeStyle::is_default")]
    pub style: StrokeStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StrokeStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    pub opacity: f32,
    pub dashed: bool,
    pub hatch: bool,
    pub rotation: f32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            fill: None,
            opacity: 1.,
            dashed: false,
            hatch: false,
            rotation: 0.,
        }
    }
}

impl StrokeStyle {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn fill_rgb(&self) -> Option<u32> {
        self.fill.as_deref().and_then(parse_color)
    }
}

fn parse_color(color: &str) -> Option<u32> {
    let hex = color.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn unit(n: f32) -> bool {
    (0.0..=1.0).contains(&n)
}

fn automatic(a: &[Option<[f32; 2]>; 2]) -> bool {
    a == &[None; 2]
}
fn unbound(b: &[Option<Uuid>; 2]) -> bool {
    b == &[None; 2]
}
impl Stroke {
    pub fn connector(&self) -> bool {
        matches!(self.shape, Shape::Arrow | Shape::Line)
    }
    pub fn bindable(&self) -> bool {
        matches!(
            self.shape,
            Shape::Rectangle | Shape::Ellipse | Shape::Diamond
        )
    }
    pub fn rgb(&self) -> Option<u32> {
        parse_color(&self.color)
    }

    fn valid(&self) -> bool {
        self.rgb().is_some()
            && (self.style.fill.is_none() || self.style.fill_rgb().is_some())
            && unit(self.style.opacity)
            && self.style.rotation.is_finite()
            && (0.5..=64.0).contains(&self.width)
            && !self.points.is_empty()
            && (self.shape == Shape::Pen || self.points.len() == 2)
            && (self.shape != Shape::Pen || self.text.is_empty())
            && self.points.iter().all(|[x, y]| unit(*x) && unit(*y))
    }

    pub fn extents(&self) -> ([f32; 2], [f32; 2]) {
        let mut lo = [1.0_f32; 2];
        let mut hi = [0.0_f32; 2];
        for p in &self.points {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        (lo, hi)
    }

    /// Clamp a single translation so movement along the edges preserves geometry.
    pub fn translate(&mut self, delta: [f32; 2]) {
        let (lo, hi) = self.extents();
        let dx = delta[0].clamp(-lo[0], 1. - hi[0]);
        let dy = delta[1].clamp(-lo[1], 1. - hi[1]);
        for [x, y] in &mut self.points {
            *x = (*x + dx).clamp(0., 1.);
            *y = (*y + dy).clamp(0., 1.);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub cards: Vec<Card>,
    pub links: Vec<[Uuid; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: Uuid,
    pub text: String,
    pub x: f32,
    pub y: f32,
}

impl Board {
    fn valid(&self) -> bool {
        let mut cards = HashSet::new();
        let mut links = HashSet::new();
        self.cards
            .iter()
            .all(|c| unit(c.x) && unit(c.y) && cards.insert(c.id))
            && self.links.iter().all(|[a, b]| {
                a != b
                    && cards.contains(a)
                    && cards.contains(b)
                    && links.insert((a.min(b), a.max(b)))
            })
    }

    pub fn remove(&mut self, id: Uuid) {
        self.cards.retain(|c| c.id != id);
        self.links.retain(|link| !link.contains(&id));
    }

    pub fn toggle_link(&mut self, a: Uuid, b: Uuid) {
        if a == b
            || ![a, b]
                .iter()
                .all(|id| self.cards.iter().any(|c| c.id == *id))
        {
            return;
        }
        if let Some(i) = self
            .links
            .iter()
            .position(|pair| pair.contains(&a) && pair.contains(&b))
        {
            self.links.remove(i);
        } else {
            self.links.push([a, b]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_style_survives_transfer_and_invalid_values_are_rejected() {
        let style = StrokeStyle {
            fill: Some("#FFC0CB".into()),
            hatch: true,
            dashed: true,
            opacity: 0.65,
            rotation: 0.125,
        };
        let asset = Asset::new(Body::Drawing {
            strokes: vec![Stroke {
                anchors: [None; 2],
                bindings: [None; 2],
                id: Uuid::new_v4(),
                color: "#FFAA00".into(),
                width: 2.,
                shape: Shape::Ellipse,
                text: String::new(),
                points: vec![[0.1, 0.2], [0.8, 0.5]],
                style,
            }],
        });
        let encoded = asset.encode();
        assert_eq!(Asset::decode("drawing", &encoded), Some(asset));
        for bad in [
            encoded.replace("0.65", "1.01"),
            encoded.replace("#FFC0CB", "#00"),
            encoded.replace("rotation", "unknown"),
        ] {
            assert!(Asset::decode("drawing", &bad).is_none());
        }
    }

    #[test]
    fn shape_geometry_and_legacy_freehand_round_trip() {
        let mut asset = Asset::new(Body::Drawing {
            strokes: vec![Stroke {
                anchors: [None; 2],
                bindings: [None; 2],
                id: Uuid::new_v4(),
                shape: Shape::Pen,
                color: "#FF9933".into(),
                width: 1.5,
                text: String::new(),
                points: vec![[0.25, 0.25], [0.75, 0.75]],
                style: StrokeStyle::default(),
            }],
        });
        assert!(!asset.encode().contains("shape"));
        assert!(!asset.encode().contains("style"));
        assert_eq!(
            Asset::decode("drawing", &asset.encode()),
            Some(asset.clone())
        );
        for shape in [
            Shape::Rectangle,
            Shape::Diamond,
            Shape::Ellipse,
            Shape::Line,
            Shape::Arrow,
            Shape::Text,
        ] {
            let Body::Drawing { strokes } = &mut asset.body else {
                unreachable!()
            };
            strokes[0].shape = shape;
            if shape == Shape::Text {
                strokes[0].text = "Łódź".into();
            }
            assert_eq!(
                Asset::decode("drawing", &asset.encode()),
                Some(asset.clone())
            );
        }
        let bad = asset
            .encode()
            .replace("\"shape\": \"text\"", "\"shape\": \"polygon\"");
        assert!(Asset::decode("drawing", &bad).is_none());
        let Body::Drawing { strokes } = &mut asset.body else {
            unreachable!()
        };
        strokes[0].translate([-1., 1.]);
        assert_eq!(strokes[0].points, vec![[0., 0.5], [0.5, 1.]]);
        strokes[0].points.pop();
        assert!(Asset::decode("drawing", &asset.encode()).is_none());
    }

    #[test]
    fn examples_in_the_public_spec_round_trip() {
        let docs = include_str!("../../../docs/blocks.md").replace("\r\n", "\n");
        let examples: Vec<_> = docs
            .split("```json\n")
            .skip(1)
            .map(|s| s.split_once("\n```").unwrap().0)
            .collect();
        assert_eq!(examples.len(), 3);
        for (kind, raw) in ["table", "drawing", "canvas"].into_iter().zip(examples) {
            let asset = Asset::decode(kind, raw).expect("documented JSON");
            assert_eq!(Asset::decode(kind, &asset.encode()), Some(asset));
        }
    }

    #[test]
    fn malformed_table_cannot_be_edited() {
        let mut table = Table::default();
        table.add_column(ColumnKind::Text, "Task".into());
        table.add_row();
        assert!(table.set_cell(0, 0, "Plan"));
        let duplicate = table.rows[0].clone();
        table.rows.push(duplicate);
        assert!(!table.valid());
        table.rows.pop();
        table.columns[0].kind = ColumnKind::Number;
        assert!(!table.valid());
        table.columns[0].id = "other".into();
        assert!(!table.valid());
        table.rows[0].values.clear();
        assert!(table.valid());
        table.columns.push(table.columns[0].clone());
        assert!(!table.valid());
    }

    #[test]
    fn typed_cells_and_stable_keys_survive_rename_and_roundtrip() {
        let mut table = Table::default();
        table.add_column(ColumnKind::Number, "Price".into());
        table.add_column(ColumnKind::Checkbox, "Paid".into());
        table.add_row();
        assert!(table.set_cell(0, 0, "12.5"));
        assert!(table.set_cell(0, 1, "true"));
        assert!(!table.set_cell(0, 0, "NaN"));
        assert!(!table.set_cell(0, 1, "1"));
        table.columns[0].name = "Cena".into();
        assert_eq!(table.rows[0].values[&table.columns[0].id].display(), "12.5");
        let asset = Asset::new(Body::Table(table));
        assert_eq!(Asset::decode("table", &asset.encode()), Some(asset));
    }

    #[test]
    fn incompatible_and_malformed_assets_stay_read_only() {
        let mut a = Asset::new(Body::Drawing {
            strokes: Vec::new(),
        });
        assert!(Asset::decode("drawing", &a.encode()).is_some());
        assert!(Asset::decode("table", &a.encode()).is_none());
        let future = a.encode().replacen('{', r#"{"author":"x","#, 1);
        assert!(Asset::decode("drawing", &future).is_none());
        a.version = 2;
        assert!(Asset::decode("drawing", &a.encode()).is_none());
        a.version = 1;
        a.body = Body::Drawing {
            strokes: vec![Stroke {
                anchors: [None; 2],
                bindings: [None; 2],
                id: Uuid::new_v4(),
                shape: Shape::Pen,
                text: String::new(),
                color: "#123456".into(),
                width: 3.0,
                points: vec![[1.5, 0.1]],
                style: StrokeStyle::default(),
            }],
        };
        assert!(Asset::decode("drawing", &a.encode()).is_none());
    }

    #[test]
    fn links_cannot_dangle_or_duplicate() {
        let card = || Card {
            id: Uuid::new_v4(),
            text: "A".into(),
            x: 0.2,
            y: 0.2,
        };
        let mut board = Board {
            cards: vec![card(), card()],
            links: vec![],
        };
        let (a, b) = (board.cards[0].id, board.cards[1].id);
        board.toggle_link(a, a);
        board.toggle_link(a, Uuid::new_v4());
        board.toggle_link(a, b);
        assert_eq!(board.links, [[a, b]]);
        assert!(board.valid());
        board.toggle_link(b, a);
        assert!(board.links.is_empty());
        board.toggle_link(a, b);
        board.remove(b);
        assert!(board.links.is_empty());
        assert!(board.valid());
    }
}
