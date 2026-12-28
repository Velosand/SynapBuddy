use super::super::surface::project;
use gpui::{Bounds, PathBuilder, Pixels, Point, Window, fill, point, px, rgb, size};
use synapbuddy_core::rich::{Shape, Stroke};
use uuid::Uuid;

type Position = Point<Pixels>;

fn bounds_of(stroke: &Stroke, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let ([x, y], [u, v]) = stroke.extents();
    Bounds::from_corners(project(area, x, y), project(area, u, v))
}

fn rotate(p: Position, center: Position, angle: f32) -> Position {
    let (sin, cos) = angle.sin_cos();
    let d = p - center;
    center + point(d.x * cos - d.y * sin, d.y * cos + d.x * sin)
}

fn angle(stroke: &Stroke) -> f32 {
    if matches!(stroke.shape, Shape::Text | Shape::Line | Shape::Arrow) {
        0.
    } else {
        stroke.style.rotation
    }
}

pub(super) fn handles(stroke: &Stroke, area: Bounds<Pixels>) -> Vec<Position> {
    if matches!(stroke.shape, Shape::Line | Shape::Arrow) {
        return stroke
            .points
            .iter()
            .map(|&[x, y]| project(area, x, y))
            .collect();
    }
    let b = bounds_of(stroke, area);
    let c = b.center();
    let mut anchors = vec![
        b.origin,
        point(c.x, b.top()),
        point(b.right(), b.top()),
        point(b.right(), c.y),
        b.bottom_right(),
        point(c.x, b.bottom()),
        point(b.left(), b.bottom()),
        point(b.left(), c.y),
    ];
    if stroke.shape != Shape::Text {
        let y = if b.top() - area.top() < px(26.) {
            b.bottom() + px(24.)
        } else {
            b.top() - px(24.)
        };
        anchors.push(point(c.x, y));
    }
    anchors
        .into_iter()
        .map(|p| rotate(p, c, angle(stroke)))
        .collect()
}

/// Apply a drag against the pointer-down snapshot. Work in physical display
/// coordinates so the pivot, aspect ratio and grip stay correct on long pages.
pub(super) fn transform(
    stroke: &mut Stroke,
    original: &Stroke,
    area: Bounds<Pixels>,
    index: usize,
    pos: Position,
) {
    use super::super::surface::normalized;
    if matches!(original.shape, Shape::Arrow | Shape::Line) {
        if index < 2 {
            stroke.points[index] = normalized(area, pos);
        }
        return;
    }
    let b = bounds_of(original, area);
    let c = b.center();
    if index == 8 && original.shape != Shape::Text {
        let d = pos - c;
        let sign = if b.top() - area.top() < px(26.) {
            -1.
        } else {
            1.
        };
        stroke.style.rotation =
            d.y.as_f32().atan2(d.x.as_f32()) + sign * std::f32::consts::FRAC_PI_2;
        return;
    }
    let a = angle(original);
    let local = rotate(pos, c, -a);
    let mut lo = b.origin;
    let mut hi = b.bottom_right();
    match index {
        0 | 6 | 7 => lo.x = local.x,
        2..=4 => hi.x = local.x,
        _ => (),
    }
    match index {
        0..=2 => lo.y = local.y,
        4..=6 => hi.y = local.y,
        _ => (),
    }
    // Rotate the new midpoint about the *old* midpoint so that the opposite
    // anchor stays put when resizing a rotated object.
    let center = lo + (hi - lo) * 0.5;
    let shift = rotate(center, c, a) - center;
    let (min, max) = original.extents();
    for (i, (dest, &[x, y])) in stroke.points.iter_mut().zip(&original.points).enumerate() {
        let ratio = |v: f32, axis: usize| {
            let span = max[axis] - min[axis];
            if span > 0. {
                (v - min[axis]) / span
            } else if original.shape == Shape::Pen {
                0.5
            } else {
                i as f32
            }
        };
        let p = lo + point((hi.x - lo.x) * ratio(x, 0), (hi.y - lo.y) * ratio(y, 1));
        *dest = normalized(area, p + shift);
    }
}

pub(super) fn grip(stroke: &Stroke, area: Bounds<Pixels>, p: Position) -> Option<usize> {
    handles(stroke, area)
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let d = *h - p;
            (i, d.x.as_f32().hypot(d.y.as_f32()))
        })
        .filter(|(_, d)| *d < 9.)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

// Project onto the nearest outline segment, not a ray to the other object.
// A start near the center requests an automatic facing edge. Dragging a
// handle explicitly always chooses a fixed point on the perimeter.
pub(super) fn attach(
    line: &mut Stroke,
    index: usize,
    shapes: &[Stroke],
    area: Bounds<Pixels>,
    p: Position,
    automatic: bool,
    free: bool,
) {
    line.bindings[index] = None;
    line.anchors[index] = None;
    if free {
        return;
    }
    let mut best = 12.0;
    let other = line.bindings[1 - index];
    for shape in shapes
        .iter()
        .rev()
        .filter(|s| s.bindable() && Some(s.id) != other)
    {
        let b = bounds_of(shape, area);
        if b.size.width < px(1.) || b.size.height < px(1.) {
            continue;
        }
        let local = rotate(p, b.center(), -angle(shape));
        if !b.dilate(px(12.)).contains(&local) {
            continue;
        }
        let vertices = outline_points(shape, area);
        let mut closest = p;
        let mut distance = f32::INFINITY;
        for (&a, &z) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            let delta = z - a;
            let (dx, dy) = (delta.x.as_f32(), delta.y.as_f32());
            let v = p - a;
            let t = ((v.x.as_f32() * dx + v.y.as_f32() * dy) / (dx * dx + dy * dy).max(0.00001))
                .clamp(0., 1.);
            let q = a + delta * t;
            let d = q - p;
            let length = d.x.as_f32().hypot(d.y.as_f32());
            if length < distance {
                distance = length;
                closest = q;
            }
        }
        let inside = hit(shape, area, p);
        if distance > best && (!inside || line.bindings[index].is_some()) {
            continue;
        }
        best = distance.min(best);
        line.bindings[index] = Some(shape.id);
        line.anchors[index] = if automatic && inside && distance > 14. {
            None
        } else {
            Some(super::super::surface::normalized(
                b,
                rotate(closest, b.center(), -angle(shape)),
            ))
        };
    }
}

// Cast a ray from the center in the object's unrotated coordinate system.
fn boundary(s: &Stroke, area: Bounds<Pixels>, towards: Position) -> Position {
    let b = bounds_of(s, area);
    let center = b.center();
    let delta = rotate(towards, center, -angle(s)) - center;
    let x = delta.x.as_f32().abs() / (b.size.width.as_f32() / 2.).max(0.01);
    let y = delta.y.as_f32().abs() / (b.size.height.as_f32() / 2.).max(0.01);
    let scale = match s.shape {
        Shape::Ellipse => x.hypot(y),
        Shape::Diamond => x + y,
        _ => x.max(y),
    };
    rotate(center + delta * (1. / scale.max(0.001)), center, angle(s))
}

pub(in crate::blocks) fn sync(strokes: &mut [Stroke], area: Bounds<Pixels>) {
    if area.size.width <= px(0.) || area.size.height <= px(0.) {
        return;
    }
    for i in 0..strokes.len() {
        if strokes[i].bindings == [None; 2] {
            continue;
        }
        let mut points = [strokes[i].points[0], strokes[i].points[1]];
        let mut ids = strokes[i].bindings;
        let targets = ids.map(|id| strokes.iter().find(|s| Some(s.id) == id && s.bindable()));
        for j in 0..2 {
            if let Some(shape) = targets[j] {
                let [x, y] = points[1 - j];
                let end = targets[1 - j].map_or_else(
                    || project(area, x, y),
                    |s| {
                        let bounds = bounds_of(s, area);
                        strokes[i].anchors[1 - j].map_or(bounds.center(), |[u, v]| {
                            rotate(project(bounds, u, v), bounds.center(), angle(s))
                        })
                    },
                );
                let point = if let Some([x, y]) = strokes[i].anchors[j] {
                    let bounds = bounds_of(shape, area);
                    rotate(project(bounds, x, y), bounds.center(), angle(shape))
                } else {
                    boundary(shape, area, end)
                };
                points[j] = super::super::surface::normalized(area, point);
            } else {
                ids[j] = None;
            }
        }
        strokes[i].points.copy_from_slice(&points);
        for (binding, anchor) in ids.iter().zip(&mut strokes[i].anchors) {
            if binding.is_none() {
                *anchor = None;
            }
        }
        strokes[i].bindings = ids;
    }
}

fn near_segment(pos: Position, a: Position, b: Position, tolerance: f32) -> bool {
    let d = b - a;
    let u = pos - a;
    let (x, y) = (d.x.as_f32(), d.y.as_f32());
    let (dx, dy) = (u.x.as_f32(), u.y.as_f32());
    let t = ((x * dx + y * dy) / (x * x + y * y).max(0.0001)).clamp(0., 1.);
    (dx - x * t).hypot(dy - y * t) <= tolerance
}

pub(super) fn hit(stroke: &Stroke, area: Bounds<Pixels>, p: Position) -> bool {
    let p = rotate(p, bounds_of(stroke, area).center(), -angle(stroke));
    let slop = 5. + stroke.width / 2.;
    if stroke.connector() && !stroke.text.is_empty() {
        let d = p - bounds_of(stroke, area).center();
        if d.y.as_f32().abs() <= 14.
            && d.x.as_f32().abs()
                <= (stroke.text.chars().count() as f32 * 4.4 + 9.).clamp(24., 120.)
        {
            return true;
        }
    }
    if matches!(stroke.shape, Shape::Pen | Shape::Line | Shape::Arrow) {
        let mut start = project(area, stroke.points[0][0], stroke.points[0][1]);
        return stroke.points.iter().any(|&[x, y]| {
            let end = project(area, x, y);
            let near = near_segment(p, start, end, slop);
            start = end;
            near
        });
    }
    let b = bounds_of(stroke, area);
    let offset = p - b.center();
    let x = offset.x.as_f32().abs() / (b.size.width.as_f32() / 2. + slop);
    let y = offset.y.as_f32().abs() / (b.size.height.as_f32() / 2. + slop);
    match stroke.shape {
        Shape::Ellipse => x * x + y * y <= 1.,
        Shape::Diamond => x + y <= 1.,
        _ => x.max(y) <= 1.,
    }
}

fn outline_points(stroke: &Stroke, area: Bounds<Pixels>) -> Vec<Position> {
    let b = bounds_of(stroke, area);
    let c = b.center();
    let a = angle(stroke);
    let vertices = match stroke.shape {
        Shape::Rectangle | Shape::Text => vec![
            b.origin,
            point(b.right(), b.top()),
            b.bottom_right(),
            point(b.left(), b.bottom()),
        ],
        Shape::Ellipse | Shape::Diamond => {
            let count = if stroke.shape == Shape::Diamond {
                4
            } else {
                96
            };
            (0..count)
                .map(|i| {
                    let (s, cos) = (std::f32::consts::TAU * i as f32 / count as f32).sin_cos();
                    c + point(b.size.width * (cos * 0.5), b.size.height * (s * 0.5))
                })
                .collect()
        }
        _ => stroke
            .points
            .iter()
            .map(|&[x, y]| project(area, x, y))
            .collect(),
    };
    if a == 0. {
        vertices
    } else {
        vertices.into_iter().map(|v| rotate(v, c, a)).collect()
    }
}

// All fillable silhouettes are convex. Intersect each diagonal x+y=k
// with opposite edges, then paint only between those intersections.
fn hatch(vertices: &[Position]) -> PathBuilder {
    let sum = |p: Position| (p.x + p.y).as_f32();
    let min = vertices
        .iter()
        .map(|&p| sum(p))
        .fold(f32::INFINITY, f32::min);
    let max = vertices
        .iter()
        .map(|&p| sum(p))
        .fold(f32::NEG_INFINITY, f32::max);
    let mut path = PathBuilder::stroke(px(1.7));
    let mut level = min + 3.;
    while level < max {
        let mut start = None;
        for (&p, &q) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            let (u, v) = (sum(p), sum(q));
            if (u <= level) != (v <= level) {
                let hit = p + (q - p) * ((level - u) / (v - u));
                if let Some(first) = start {
                    path.move_to(first);
                    path.line_to(hit);
                    break;
                }
                start = Some(hit);
            }
        }
        level += 9.;
    }
    path
}

fn paint_element(stroke: &Stroke, area: Bounds<Pixels>, window: &mut Window) {
    let vertices = outline_points(stroke, area);
    let color = rgb(stroke.rgb().expect("validated color")).opacity(stroke.style.opacity);
    let width = px(stroke.width);
    let closed = matches!(
        stroke.shape,
        Shape::Text | Shape::Ellipse | Shape::Diamond | Shape::Rectangle
    );
    if closed && let Some(fill_color) = stroke.style.fill_rgb() {
        let mut base = PathBuilder::fill();
        base.add_polygon(&vertices, true);
        let opacity = stroke.style.opacity;
        let tint = rgb(fill_color);
        if let Ok(path) = base.build() {
            window.paint_path(
                path,
                tint.opacity(if stroke.style.hatch {
                    opacity * 0.13
                } else {
                    opacity
                }),
            );
        }
        if stroke.style.hatch
            && let Ok(path) = hatch(&vertices).build()
        {
            window.paint_path(path, tint.opacity(opacity));
        }
    }
    if stroke.shape == Shape::Text {
        return;
    }
    if vertices.len() == 1 {
        let r = width * 0.5;
        window.paint_quad(
            fill(
                Bounds::new(vertices[0] - point(r, r), size(width, width)),
                color,
            )
            .corner_radii(r),
        );
        return;
    }
    let mut path = PathBuilder::stroke(width);
    if stroke.style.dashed {
        path = path.dash_array(&[width * 2. + px(5.), width + px(3.)]);
    }
    path.add_polygon(&vertices, closed);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
    if stroke.shape == Shape::Arrow {
        let end = vertices[1];
        let d = end - vertices[0];
        let angle = d.y.as_f32().atan2(d.x.as_f32());
        let length = d.y.as_f32().hypot(d.x.as_f32());
        let head = px((10. + stroke.width * 1.6).min(length * 0.45));
        let mut arrow = PathBuilder::stroke(width);
        for a in [angle - 0.51, angle + 0.51] {
            arrow.move_to(end);
            arrow.line_to(end - point(head * a.cos(), head * a.sin()));
        }
        if let Ok(path) = arrow.build() {
            window.paint_path(path, color);
        }
    }
}

pub(in crate::blocks) fn paint(
    strokes: &[Stroke],
    selected: Option<Uuid>,
    dragging: bool,
    area: Bounds<Pixels>,
    accent: u32,
    window: &mut Window,
) {
    for stroke in strokes {
        if stroke.shape != Shape::Pen && stroke.points[0] == stroke.points[1] {
            continue;
        }
        paint_element(stroke, area, window);
    }
    if dragging
        && let Some(link) = selected
            .and_then(|id| strokes.iter().find(|s| s.id == id))
            .or_else(|| strokes.last())
            .filter(|s| s.connector())
    {
        for (i, id) in link.bindings.iter().enumerate() {
            if let Some(shape) = strokes.iter().find(|s| Some(s.id) == *id) {
                let mut halo = PathBuilder::stroke(px(7.));
                halo.add_polygon(&outline_points(shape, area), true);
                if let Ok(path) = halo.build() {
                    window.paint_path(path, rgb(accent).opacity(0.25));
                }
                let [x, y] = link.points[i];
                let p = project(area, x, y);
                window.paint_quad(
                    fill(
                        Bounds::new(p - point(px(8.), px(8.)), size(px(16.), px(16.))),
                        rgb(accent).opacity(0.55),
                    )
                    .corner_radii(px(8.)),
                );
            }
        }
    }
    if let Some(stroke) = strokes.iter().find(|s| Some(s.id) == selected) {
        let grips = handles(stroke, area);
        if grips.len() >= 8 {
            let mut outline = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(3.)]);
            outline.add_polygon(&[grips[0], grips[2], grips[4], grips[6]], true);
            if grips.len() > 8 {
                let b = bounds_of(stroke, area);
                outline.move_to(if b.top() - area.top() < px(26.) {
                    grips[5]
                } else {
                    grips[1]
                });
                outline.line_to(grips[8]);
            }
            if let Ok(path) = outline.build() {
                window.paint_path(path, rgb(accent));
            }
        }
        for (i, p) in grips.into_iter().enumerate() {
            let linked = stroke.connector() && stroke.bindings[i].is_some();
            let radius = if i == 8 || linked { px(5.) } else { px(4.) };
            let dim = size(radius * 2., radius * 2.);
            window.paint_quad(
                fill(Bounds::new(p - point(radius, radius), dim), rgb(accent))
                    .corner_radii(if i == 8 || linked { radius } else { px(2.) }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connector_tracks_shape_transforms_and_detaches_after_delete() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        let object = |shape, x| Stroke {
            shape,
            id: Uuid::new_v4(),
            color: "#543210".into(),
            width: 2.,
            style: Default::default(),
            points: vec![[x, 0.2], [x + 0.2, 0.4]],
            anchors: [None; 2],
            bindings: [None; 2],
            text: "Label".into(),
        };
        let mut objects = vec![
            object(Shape::Rectangle, 0.1),
            object(Shape::Ellipse, 0.7),
            object(Shape::Arrow, 0.3),
        ];
        objects[2].bindings = [Some(objects[0].id), Some(objects[1].id)];
        sync(&mut objects, area);
        let old = objects[2].points.clone();
        assert!((old[0][0] - 0.3).abs() < 0.0001 && (old[1][0] - 0.7).abs() < 0.0001);
        objects[0].style.rotation = 0.4;
        objects[0].translate([0., 0.3]);
        sync(&mut objects, area);
        let pts = objects[2].points.clone();
        for i in 0..2 {
            assert_ne!(pts[i], old[i]);
            assert!(hit(&objects[i], area, project(area, pts[i][0], pts[i][1])));
        }
        objects.remove(0);
        sync(&mut objects, area);
        assert_eq!(objects[1].bindings, [None, Some(objects[0].id)]);
        assert_eq!(objects[1].points[0], pts[0]);
    }

    #[test]
    fn transform_uses_page_pixels_and_keeps_anchor_fixed() {
        let area = Bounds::new(point(px(80.), px(-680.)), size(px(800.), px(10_000.)));
        let mut original = Stroke {
            anchors: [None; 2],
            bindings: [None; 2],
            id: Uuid::new_v4(),
            color: "#123456".into(),
            width: 2.,
            shape: Shape::Rectangle,
            text: String::new(),
            points: vec![[0.3, 0.08], [0.7, 0.09]],
            style: Default::default(),
        };
        let b = bounds_of(&original, area);
        let p = b.center() + point(px(120.), px(0.));
        assert!(hit(&original, area, p));
        let mut rotated = original.clone();
        transform(&mut rotated, &original, area, 8, p);
        assert!(!hit(&rotated, area, p));
        assert!(hit(&rotated, area, b.center() + point(px(0.), px(120.))));
        for i in 0..8 {
            let grips = handles(&rotated, area);
            let mut next = rotated.clone();
            transform(
                &mut next,
                &rotated,
                area,
                i,
                grips[i] + point(px(15.), px(25.)),
            );
            let fixed = (i + 4) % 8;
            let delta = handles(&next, area)[fixed] - grips[fixed];
            assert!(delta.x.as_f32().abs() < 0.01 && delta.y.as_f32().abs() < 0.01);
        }
        original.shape = Shape::Pen;
        original.points.insert(1, [0.5, 0.085]);
        let mut next = original.clone();
        transform(&mut next, &original, area, 4, project(area, 0.9, 0.10));
        assert!((next.points[1][0] - 0.6).abs() < 0.00001);
        assert!((next.points[1][1] - 0.09).abs() < 0.00001);
        assert!(hatch(&outline_points(&rotated, area)).build().is_ok());
    }
    #[test]
    fn hit_testing_uses_real_geometry_and_display_scale() {
        let area = Bounds::new(point(px(50.), px(80.)), size(px(300.), px(200.)));
        let mut object = Stroke {
            anchors: [None; 2],
            bindings: [None; 2],
            id: Uuid::new_v4(),
            color: "#112233".into(),
            width: 2.,
            shape: Shape::Arrow,
            style: Default::default(),
            text: String::new(),
            points: vec![[1., 1.], [0., 0.]],
        };
        let corner = project(area, 0.05, 0.95);
        assert!(hit(&object, area, area.center()));
        assert!(!hit(&object, area, corner));
        assert_eq!(handles(&object, area)[0], area.bottom_right());
        for shape in [Shape::Diamond, Shape::Ellipse] {
            object.shape = shape;
            assert!(hit(&object, area, area.center()));
            assert!(!hit(&object, area, corner));
        }
        object.shape = Shape::Rectangle;
        assert!(hit(&object, area, corner));
    }
}
