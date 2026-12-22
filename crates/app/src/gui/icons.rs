//! Line icons, drawn at exactly the size they appear on this screen.

use egui::{Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2};
use resvg::{tiny_skia, usvg};
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex};

macro_rules! icons {
    ($($name:ident $path:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { Logo, $($name),* }
        impl Icon {
            #[cfg(test)]
            pub const ALL: &[Icon] = &[Icon::Logo, $(Icon::$name),*];
            fn path(self) -> &'static str {
                match self { Icon::Logo => "", $(Icon::$name => $path),* }
            }
        }
    };
}
icons! {
    Play "M6 4Q6 2 8 3L21 11Q22.5 12 21 13L8 21Q6 22 6 20Z"
    Assist "M10 3Q10 11 2 12Q10 13 10 21Q11 13 18 12Q11 11 10 3ZM19 2V8M16 5H22"
    Select "M4 3l15 9-7 1-3 7z M14 16l5 5"
    Hand "M6 13V6a1.6 1.6 0 013.2 0v5-7.5a1.6 1.6 0 013.2 0V11 5a1.6 1.6 0 013.2 0v6-3a1.6 1.6 0 013.2 0v6q0 8-7 8-3.5 0-5.5-3l-4-6q-.6-2 1.3-2z"
    Build "M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10m-5-7h3m-1.5-1.9v3.8"
    Erase "M3 14 14 3q1-1 2 0l5 5q1 1 0 2L10 21H8l-5-5q-1-1 0-2zM7 10l7 7M10 21h11"
    Paint "M10 13 19 3q3-2 2 2L13 16z M12 16q0 6-10 5 2-1 3-5 2-5 7 0z"
    Pick "M14 5l2 2 4-4a2 2 0 0 1 2 3l-4 4 2 2-2 2-8-7zM12 9l-8 8-1 4 4-1 8-8"
    Fill "M3 13 13 3l8 8-10 10q-1 1-2 0l-6-6q-1-1 0-2M5 11h15M4 2l8 8M20 16q-4 6 0 6t0-6"
    Line "M4 17h4v4H4zM16 3h4v4h-4zM8 17l8-10"
    Box "M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10"
    Cylinder "M4 6a8 3.5 0 1 0 16 0 8 3.5 0 1 0-16 0v12a8 3.5 0 1 0 16 0V6"
    Sphere "M2.5 12a9.5 9.5 0 1 0 19 0 9.5 9.5 0 1 0-19 0 M3 12c0 5 18 5 18 0 M12 3c-7 4-7 14 0 18"
    Paste "M8 5H5v16h14V5h-3M8 3h8v4H8zM9 12h6m-6 4h4"
    Undo "M9 5 3 11l6 6M3 11h11q7 0 7 8"
    Redo "M15 5l6 6-6 6M21 11H10q-7 0-7 8"
    Save "M3 4v16q0 1 1 1h16q1 0 1-1V7l-4-4H4q-1 0-1 1M7 3v6h9V3M7 21v-8h10v8"
    Export "M12 16V3M7 8l5-5 5 5M3 15v5h18v-5"
    Down "M6 9l6 6 6-6"
    Right "M9 6l6 6-6 6"
    Grid "M4 4h16v16H4z M4 10h16M4 15h16M10 4v16M15 4v16"
    Focus "M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6 M8 8h8v8H8z"
    Layers "M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5"
    Search "M17 10a7 7 0 1 0-14 0 7 7 0 1 0 14 0m-2 5 6 6"
    Library "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z"
    Star "M12 2l3 6 7 1-5 5 1.2 7-6.2-3.3L5.8 21 7 14 2 9l7-1z"
    Settings "M3 6h4m4 0h10M3 12h10m4 0h4M3 18h4m4 0h10M7 4h4v4H7zM13 10h4v4h-4zM7 16h4v4H7z"
    Palette "M3 4h6v14a3 3 0 0 1-6 0zM9 10l5-5 4 4L9 18M6 21h15v-6h-9M6 18h.1M3 9h6"
    List "M9 6h12M9 12h12M9 18h12M3 6h1M3 12h1M3 18h1"
    Check "M9 5H5v16h14V5h-4M9 3h6v4H9zM8 13l3 3 5-6"
    Tick "M5 12.5l4.7 4.8L19.5 7"
    Close "M6 6l12 12M18 6L6 18"
    Axis "M4 12h16M12 4v16M6 12a6 6 0 1 0 12 0 6 6 0 1 0-12 0"
    Help "M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M9 9a3 3 0 1 1 4 3l-1 1v1m0 3v.2"
    Edit "M3 17 17 3l4 4L7 21H3zM14 6l4 4"
    Ruler "M3 16 16 3l5 5L8 21zM7 12l2 2m1-5 3 3m0-6 2 2"
    Mouse "M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0zM12 6v4"
    Speed "M3 18a10 10 0 1 1 18 0H3zM12 14l5-6M6 12h1m5-6v1"
    New "M4 12h16M12 4v16"
    Sun "M7 12a5 5 0 1 0 10 0 5 5 0 1 0-10 0M12 1v2m11 9h-2m-9 11v-2M1 12h2M4 4l1.5 1.5M20 4l-1.5 1.5M4 20l1.5-1.5M20 20l-1.5-1.5"
}
impl Icon {
    fn svg(self) -> String {
        const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none">"#;
        if self == Self::Logo {
            return format!(
                r##"{HEAD}<path fill="#68ecc1" d="M1 6 12 0l11 6-11 6z"/><path fill="#4dcda9" d="m1 9 11 6 11-6v4l-11 6L1 13z"/><path fill="#2c967f" d="m1 15 11 6 11-6v3l-11 6L1 18z"/></svg>"##
            );
        }
        let path = self.path();
        format!(
            r##"{HEAD}<path d="{path}" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
        )
    }
    /// White on clear, or the logo in its colors.
    pub fn draw(self, side: u32) -> ColorImage {
        let pixels = render(&self.svg(), side, 24.0).unwrap_or_default();
        ColorImage::from_rgba_unmultiplied([side as usize; 2], &pixels)
    }
}
/// Draw a square picture that is `units` wide, as RGBA.
pub fn render(svg: &str, side: u32, units: f32) -> Option<Vec<u8>> {
    let mut pixels = tiny_skia::Pixmap::new(side, side)?;
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let scale = side as f32 / units;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixels.as_mut());
    Some(
        pixels
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect(),
    )
}
pub fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(render(&Icon::Logo.svg(), 64, 24.0)?, 64, 64).ok()
}

/// Icons already drawn, by their size in physical pixels.
#[derive(Clone, Default)]
struct Drawn(Arc<Mutex<FxHashMap<(Icon, u32), TextureHandle>>>);

/// Paint an icon of `side` logical pixels around `center`, on whole physical pixels.
pub fn paint(ui: &Ui, icon: Icon, center: Pos2, side: f32, color: Color32) {
    let scale = ui.ctx().pixels_per_point();
    let pixels = (side * scale).round().max(1.0);
    let drawn = ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<Drawn>(egui::Id::NULL).clone());
    let texture = drawn
        .0
        .lock()
        .expect("icons")
        .entry((icon, pixels as u32))
        .or_insert_with(|| ui.ctx().load_texture("icon", icon.draw(pixels as u32), TextureOptions::NEAREST))
        .id();
    let corner = ((center - Vec2::splat(side / 2.0)).to_vec2() * scale).round() / scale;
    let rect = Rect::from_min_size(corner.to_pos2(), Vec2::splat(pixels / scale));
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let tint = if icon == Icon::Logo { Color32::WHITE } else { color };
    ui.painter().image(texture, rect, uv, tint);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_something_inside_its_box() {
        for icon in Icon::ALL {
            let image = icon.draw(34);
            let seen = image.pixels().iter().filter(|p| p.a() > 60).count();
            assert!((40..800).contains(&seen), "{icon:?} covers {seen} pixels");
        }
    }
}
