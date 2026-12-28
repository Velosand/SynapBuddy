use super::super::surface::project;
use gpui::{
    BorderStyle, Bounds, PathBuilder, Pixels, Point, Window, fill, outline, point, px, rgb, size,
};
use synapbuddy_core::rich::{Shape, Stroke};
use uuid::Uuid;

type Position = Point<Pixels>;

fn bounds_of(stroke: &Stroke, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let ([x, y], [u, v]) = stroke.extents();
    Bounds::from_corners(project(area, x, y), project(area, u, v))
}

pub(super) fn handles(stroke: &Stroke, area: Bounds<Pixels>) -> [Position; 2] {
    if matches!(stroke.shape, Shape::Line | Shape::Arrow) {
        return [stroke.points[0], stroke.points[1]].map(|[x, y]| project(area, x, y));
    }
    let b = bounds_of(stroke, area);
    [b.origin, b.bottom_right()]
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
    let slop = 5. + stroke.width / 2.;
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

fn paint_element(stroke: &Stroke, area: Bounds<Pixels>, window: &mut Window) {
    let color = rgb(stroke.rgb().expect("validated color"));
    let width = px(stroke.width);
    let mut path = PathBuilder::stroke(width);
    let p = |i: usize| {
        let [x, y] = stroke.points[i];
        project(area, x, y)
    };
    match stroke.shape {
        Shape::Text => return,
        Shape::Pen if stroke.points.len() == 1 => {
            let r = width * 0.5;
            window.paint_quad(
                fill(Bounds::new(p(0) - point(r, r), size(width, width)), color).corner_radii(r),
            );
            return;
        }
        Shape::Pen | Shape::Line | Shape::Arrow => {
            path.move_to(p(0));
            for i in 1..stroke.points.len() {
                path.line_to(p(i));
            }
            if stroke.shape == Shape::Arrow {
                let d = p(1) - p(0);
                let angle = d.y.as_f32().atan2(d.x.as_f32());
                let length = d.y.as_f32().hypot(d.x.as_f32());
                let head = px((10. + stroke.width * 1.6).min(length * 0.45));
                for a in [angle - 0.51, angle + 0.51] {
                    path.move_to(p(1));
                    path.line_to(p(1) - point(head * a.cos(), head * a.sin()));
                }
            }
        }
        Shape::Rectangle | Shape::Diamond | Shape::Ellipse => {
            let bounds = bounds_of(stroke, area);
            let c = bounds.center();
            let x = bounds.size.width * 0.5;
            let y = bounds.size.height * 0.5;
            if stroke.shape == Shape::Rectangle {
                path.move_to(bounds.origin);
                path.line_to(point(bounds.right(), bounds.top()));
                path.line_to(bounds.bottom_right());
                path.line_to(point(bounds.left(), bounds.bottom()));
            } else {
                let n = if stroke.shape == Shape::Diamond {
                    4
                } else {
                    96
                };
                path.move_to(c + point(x, px(0.)));
                for i in 1..n {
                    let a = std::f32::consts::TAU * (i as f32) / (n as f32);
                    path.line_to(c + point(x * a.cos(), y * a.sin()));
                }
            }
            path.close();
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub(in crate::blocks) fn paint(
    strokes: &[Stroke],
    selected: Option<Uuid>,
    area: Bounds<Pixels>,
    accent: u32,
    window: &mut Window,
) {
    for stroke in strokes {
        paint_element(stroke, area, window);
    }
    if let Some(stroke) = strokes.iter().find(|s| Some(s.id) == selected) {
        let b = bounds_of(stroke, area);
        let margin = point(px(4.), px(4.));
        window.paint_quad(outline(
            Bounds::from_corners(b.origin - margin, b.bottom_right() + margin),
            rgb(accent),
            BorderStyle::Dashed,
        ));
        if stroke.shape != Shape::Pen {
            for p in handles(stroke, area) {
                window.paint_quad(
                    fill(Bounds::new(p - margin, size(px(8.), px(8.))), rgb(accent))
                        .corner_radii(px(2.)),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hit_testing_uses_real_geometry_and_display_scale() {
        let area = Bounds::new(point(px(50.), px(80.)), size(px(300.), px(200.)));
        let mut object = Stroke {
            id: Uuid::new_v4(),
            color: "#112233".into(),
            width: 2.,
            shape: Shape::Arrow,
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
