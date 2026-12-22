//! Outlines over the build: boxes, silhouettes, faces and lines, sharp at every zoom.

use super::theme;
use egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::{Color32, Painter, Pos2, Shape, Stroke, pos2, vec2};
use glam::{DVec2, DVec3};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use strata_assets::Look;
use strata_core::{Area, Id, Pos};
use strata_edit::camera::View;
use strata_edit::{Color, Mark, Outline};

/// Models with more faces keep the plain box of their cell.
const MOST_FACES: usize = 256;

/// From the world to places on the screen.
#[derive(Clone, Copy)]
pub struct Eye<'a> {
    pub view: &'a View,
    /// The corner of the view, in points.
    pub corner: Pos2,
    /// Physical pixels in a point.
    pub scale: f64,
}
impl Eye<'_> {
    /// None behind the eye, or too close to it.
    pub fn at(&self, p: DVec3) -> Option<Pos2> {
        let p = self.view.project(p)? / self.scale;
        Some(self.corner + vec2(p.x as f32, p.y as f32))
    }
    /// The part of a line or a flat shape in front of the eye and not far outside the view.
    /// Shapes keep their last side: `closed`.
    fn visible(&self, points: &[DVec3], closed: bool) -> Vec<DVec3> {
        const NEAR: f64 = 0.03;
        let v = self.view;
        let tall = v.half_span * 2.0;
        let wide = tall * v.size.x / v.size.y;
        let inside = |plane: usize, p: DVec3| {
            let p = p - v.eye;
            let depth = p.dot(v.forward);
            let reach = if v.flat { v.distance } else { depth };
            match plane {
                0 => depth - NEAR,
                1 => reach * wide - p.dot(v.right),
                2 => reach * wide + p.dot(v.right),
                3 => reach * tall - p.dot(v.up),
                _ => reach * tall + p.dot(v.up),
            }
        };
        let mut left = points.to_vec();
        for plane in 0..5 {
            if left.iter().all(|p| inside(plane, *p) >= 0.0) {
                continue;
            }
            let sides = if closed { left.len() } else { left.len().saturating_sub(1) };
            let mut kept = Vec::with_capacity(left.len() + 2);
            for i in 0..sides {
                let (a, b) = (left[i], left[(i + 1) % left.len()]);
                let (from, to) = (inside(plane, a), inside(plane, b));
                if from >= 0.0 {
                    kept.push(a);
                }
                if (from >= 0.0) != (to >= 0.0) {
                    kept.push(a + (b - a) * (from / (from - to)));
                }
                if !closed && i + 1 == sides && to >= 0.0 {
                    kept.push(b);
                }
            }
            left = kept;
        }
        left
    }
    fn shape(&self, points: &[DVec3]) -> Vec<Pos2> {
        self.visible(points, true).into_iter().filter_map(|p| self.at(p)).collect()
    }
    fn line(&self, a: DVec3, b: DVec3) -> Option<[Pos2; 2]> {
        match self.visible(&[a, b], false)[..] {
            [a, b] => Some([self.at(a)?, self.at(b)?]),
            _ => None,
        }
    }
    fn faces(&self, normal: DVec3, point: DVec3) -> bool {
        let ray = if self.view.flat { self.view.forward } else { point - self.view.eye };
        normal.dot(ray) < 0.0
    }
}

pub fn color(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}
fn faded(c: Color32, by: f32) -> Color32 {
    if by >= 1.0 { c } else { c.gamma_multiply(by) }
}

/// Draw marks in their order.
pub fn draw(painter: &Painter, eye: &Eye, look: &Look, marks: &[Mark]) {
    for m in marks {
        let c = color(m.color);
        match m.outline {
            Outline::Cells(area) => cells(painter, eye, area, c, m.fill, m.opacity),
            Outline::Block(cell, id) => {
                if !block(painter, eye, look, cell, id, c, m.fill, m.opacity) {
                    cells(painter, eye, Area::at(cell), c, m.fill, m.opacity);
                }
            }
            Outline::Face { lo, hi, normal } => {
                contour(painter, &eye.shape(&side(lo, hi, normal)), c, m.fill, m.opacity);
            }
            Outline::Line(a, b) => {
                if let Some(line) = eye.line(a, b) {
                    painter.line_segment(line, Stroke::new(2.0, faded(c, m.opacity)));
                }
            }
        }
    }
}
/// The corners of one side of a box, around its edge.
fn side(lo: DVec3, hi: DVec3, normal: Pos) -> [DVec3; 4] {
    let axis = (0..3).find(|a| normal[*a] != 0).unwrap_or(1);
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let at = if normal[axis] > 0 { hi[axis] } else { lo[axis] };
    [(lo[u], lo[v]), (hi[u], lo[v]), (hi[u], hi[v]), (lo[u], hi[v])].map(|(a, b)| {
        let mut p = DVec3::ZERO;
        (p[axis], p[u], p[v]) = (at, a, b);
        p
    })
}
/// The twelve edges around the cells of a box, dark under light so they show on every block.
pub fn cells(painter: &Painter, eye: &Eye, area: Area, c: Color32, fill: f32, opacity: f32) {
    let (lo, hi) = (area.lo.as_dvec3(), area.hi.as_dvec3() + 1.0);
    let corner = |i: usize| {
        let pick = |axis: usize| if i >> axis & 1 == 1 { hi[axis] } else { lo[axis] };
        DVec3::new(pick(0), pick(1), pick(2))
    };
    if fill > 0.0 {
        let inside = c.gamma_multiply(fill * opacity);
        for quad in [[0, 1, 3, 2], [0, 1, 5, 4], [0, 2, 6, 4]] {
            let quad = eye.shape(&quad.map(corner));
            if quad.len() > 2 {
                painter.add(Shape::convex_polygon(quad, inside, Stroke::NONE));
            }
        }
    }
    let shade = faded(Color32::from_black_alpha(120), opacity);
    let ends = (0..8_usize).flat_map(|i| [1, 2, 4].map(|bit| (i, i | bit))).filter(|(a, b)| a != b);
    let lines: Vec<_> = ends.filter_map(|(a, b)| eye.line(corner(a), corner(b))).collect();
    for (width, color) in [(3.3, shade), (1.4, faded(c, opacity))] {
        for line in &lines {
            painter.line_segment(*line, Stroke::new(width, color));
        }
    }
}
/// The outer contour of a block as the eye sees it. False when the block has none.
#[expect(clippy::too_many_arguments)]
fn block(
    painter: &Painter,
    eye: &Eye,
    look: &Look,
    cell: Pos,
    id: Id,
    c: Color32,
    fill: f32,
    opacity: f32,
) -> bool {
    let model = look.model(id);
    if model.faces.is_empty() || model.faces.len() > MOST_FACES {
        return false;
    }
    let base = cell.as_dvec3();
    let mut quads: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut sides = Vec::new();
    for face in &model.faces {
        let p = face.p.map(|p| base + p.as_dvec3());
        if !eye.faces(face.normal.as_dvec3(), p[0]) {
            continue;
        }
        sides.extend((0..4).map(|i| (p[i], p[(i + 1) % 4], face.normal)));
        let corners = eye.visible(&p, true);
        let mut quad: Vec<_> =
            corners.into_iter().filter_map(|p| Some(eye.view.project(p)?.to_array())).collect();
        let n = quad.len();
        if n < 3 {
            continue;
        }
        // All of them run the same way round, so they add up.
        let turn = |i: usize| quad[i][0] * quad[(i + 1) % n][1] - quad[(i + 1) % n][0] * quad[i][1];
        if (0..n).map(turn).sum::<f64>() < 0.0 {
            quad.reverse();
        }
        quads.push(quad);
    }
    let shapes = quads.simplify_shape(FillRule::NonZero);
    for outer in shapes.iter().filter_map(|s| s.first()) {
        let place = |p: &[f64; 2]| {
            let p = DVec2::from_array(*p) / eye.scale;
            eye.corner + vec2(p.x as f32, p.y as f32)
        };
        contour(painter, &outer.iter().map(place).collect::<Vec<_>>(), c, fill, opacity);
    }
    // Where two sides meet, a thin line makes the shape a solid block and not a flat patch.
    let close = |a: DVec3, b: DVec3| a.abs_diff_eq(b, 1e-4);
    for (i, (a, b, normal)) in sides.iter().enumerate() {
        let meets = |s: &(DVec3, DVec3, _)| {
            s.2 != *normal && (close(s.0, *b) && close(s.1, *a) || close(s.0, *a) && close(s.1, *b))
        };
        if sides[..i].iter().any(meets)
            && let Some(line) = eye.line(*a, *b)
        {
            painter.line_segment(line, Stroke::new(1.0, c.gamma_multiply(0.7 * opacity)));
        }
    }
    true
}
/// A closed line over a dark one, filled if asked.
fn contour(painter: &Painter, points: &[Pos2], c: Color32, fill: f32, opacity: f32) {
    if points.len() < 3 {
        return;
    }
    if fill > 0.0 {
        painter.add(polygon(points, c.gamma_multiply(fill * opacity)));
    }
    let shade = Color32::from_rgba_unmultiplied(5, 15, 23, 170);
    for (width, color) in [(3.6, shade), (1.65, c)] {
        painter.add(PathShape {
            points: points.to_vec(),
            closed: true,
            fill: Color32::TRANSPARENT,
            stroke: PathStroke::new(width, faded(color, opacity)),
        });
    }
}
/// A simple polygon of any form, cut into triangles ear by ear.
fn polygon(points: &[Pos2], color: Color32) -> Mesh {
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let mut mesh = Mesh::default();
    mesh.vertices.extend(points.iter().map(|p| Vertex { pos: *p, uv: WHITE_UV, color }));
    let mut left: Vec<usize> = (0..points.len()).collect();
    let area: f32 = (1..points.len() - 1).map(|i| cross(points[0], points[i], points[i + 1])).sum();
    let way = area.signum();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|i| {
            let [a, b, c] = [left[(i + n - 1) % n], left[*i], left[(i + 1) % n]].map(|k| points[k]);
            // A corner on the edge of an ear counts too, or the cut would run along the outside.
            let inside = |p: Pos2| {
                p != a
                    && p != b
                    && p != c
                    && [(a, b), (b, c), (c, a)].iter().all(|(from, to)| cross(*from, *to, p) * way >= 0.0)
            };
            cross(a, b, c) * way >= 0.0 && !left.iter().any(|k| inside(points[*k]))
        });
        let i = ear.unwrap_or(0);
        mesh.add_triangle(left[(i + n - 1) % n] as u32, left[i] as u32, left[(i + 1) % n] as u32);
        left.remove(i);
    }
    mesh
}

/// A short text beside the pointer.
pub fn label(painter: &Painter, at: Pos2, text: &str, c: Color32, widest: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), theme::font(12.0, 600), c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(widest);
    let galley = painter.layout_job(job);
    let rect = egui::Rect::from_min_size(at, vec2(galley.size().x + 24.0, 29.0));
    let edge = Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 105, 121, 190));
    let back = Color32::from_rgba_unmultiplied(15, 22, 30, 240);
    painter.rect(rect, 7.0, back, edge, egui::StrokeKind::Inside);
    painter.galley(pos2(at.x + 12.0, rect.center().y - galley.size().y / 2.0), galley, c);
}
/// The width of such a label.
pub fn label_width(painter: &Painter, text: &str, widest: f32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::font(12.0, 600), Color32::WHITE);
    galley.size().x.min(widest) + 24.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_around_the_eye_keeps_the_lines_in_front() {
        let view = View::first_person(DVec3::new(0.5, 2.0, 0.5), 0.0, 0.0, 70, DVec2::new(800.0, 600.0));
        let eye = Eye { view: &view, corner: Pos2::ZERO, scale: 1.0 };
        let (behind, ahead) = (view.eye - view.forward * 50.0, view.eye + view.forward * 50.0);
        let aside = view.right * 5.0;
        assert_eq!(eye.at(behind + aside), None);
        // It leaves the view at its edge, and ends where the whole line ends.
        let [a, b] = eye.line(behind + aside, ahead + aside).expect("half of the line is in front");
        assert!(a.x > 800.0 && a.x < 2000.0, "{a}");
        assert_eq!(Some(b), eye.at(ahead + aside));
        assert_eq!(eye.line(behind, behind + aside), None);
        let floor = [(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0)].map(|(x, z)| DVec3::new(x, 0.0, z));
        let shape = eye.shape(&floor);
        assert!(shape.len() > 3 && shape.iter().all(|p| p.y > 300.0 && p.x.abs() < 3000.0), "{shape:?}");
    }

    #[test]
    fn a_hollow_form_is_filled_without_overlap() {
        // An L, both ways round.
        let mut l =
            [(0, 0), (4, 0), (4, 2), (2, 2), (2, 4), (0, 4)].map(|(x, y)| pos2(x as f32, y as f32)).to_vec();
        for _ in 0..2 {
            let mesh = polygon(&l, Color32::WHITE);
            let area: f32 = mesh
                .indices
                .chunks(3)
                .map(|t| {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
                    ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0
                })
                .sum();
            assert_eq!((mesh.indices.len(), area), (12, 12.0));
            l.reverse();
        }
    }
}
