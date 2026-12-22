//! Colors, type and the look of standard controls.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Vec2};

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
/// An opaque color made see-through.
pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}
pub const HEADER: Color32 = rgb(0x18_1b_20);
pub const WINDOW: Color32 = rgb(0x1b_1e_24);
pub const FLOAT: Color32 = rgb(0x1d_21_28);
pub const LIST: Color32 = rgb(0x17_1a_1f);
pub const FIELD: Color32 = rgb(0x13_16_1b);
pub const TEXT_AREA: Color32 = rgb(0x14_19_1f);
pub const TIP: Color32 = rgb(0x11_14_19);
pub const TABLE_HEAD: Color32 = rgb(0x27_2c_33);
pub const ROW_ALT: Color32 = rgb(0x1d_21_29);
pub const ROW_HOVER: Color32 = rgb(0x27_30_3a);
pub const ROW_ON: Color32 = rgb(0x28_50_49);
pub const ROW_ON_TEXT: Color32 = rgb(0xa6_f5_dd);
pub const CONTROL: Color32 = rgb(0x28_2c_34);
pub const CONTROL_HOVER: Color32 = rgb(0x33_38_42);
pub const CONTROL_PRESSED: Color32 = rgb(0x15_1a_20);
pub const CONTROL_OFF: Color32 = rgb(0x20_24_2a);
pub const CHECKED: Color32 = rgb(0x1e_40_3a);
pub const CHECKED_LINE: Color32 = rgb(0x31_64_59);
pub const CHECKED_TEXT: Color32 = rgb(0x6c_e4_c2);
pub const MENU: Color32 = rgb(0x22_26_2e);
pub const MENU_LINE: Color32 = rgb(0x42_48_52);
pub const MENU_HOVER: Color32 = rgb(0x35_41_48);
pub const LINE: Color32 = rgb(0x31_35_3c);
pub const CONTROL_LINE: Color32 = rgb(0x38_3e_48);
pub const LINE_OFF: Color32 = rgb(0x30_36_40);
pub const FLOAT_LINE: Color32 = rgb(0x40_46_50);
pub const TEXT: Color32 = rgb(0xe0_e5_eb);
pub const BRIGHT: Color32 = rgb(0xf2_f5_f8);
pub const MUTED: Color32 = rgb(0xaa_b5_c4);
pub const TINY: Color32 = rgb(0xa7_b3_c5);
pub const RAIL: Color32 = rgb(0xc4_cd_d9);
pub const PLACEHOLDER: Color32 = rgb(0x92_9f_b0);
pub const PROBLEM: Color32 = rgb(0xff_b5_a4);
pub const DISABLED: Color32 = rgb(0x82_90_a2);
pub const ICON: Color32 = rgb(0xc6_ce_d8);
pub const ICON_ON: Color32 = rgb(0x67_e8_bf);
pub const ACCENT: Color32 = rgb(0x6d_e5_c1);
pub const PRIMARY: Color32 = rgb(0x65_e4_bc);
pub const PRIMARY_LINE: Color32 = rgb(0x7a_f1_cb);
pub const PRIMARY_HOVER: Color32 = rgb(0x84_ee_ca);
pub const PRIMARY_PRESSED: Color32 = rgb(0x41_cd_a5);
pub const ON_PRIMARY: Color32 = rgb(0x10_2d_27);
pub const FOCUS: Color32 = rgb(0xb1_db_ff);
pub const FIELD_FOCUS: Color32 = rgb(0x65_df_ba);
pub const SELECTION: Color32 = rgb(0x33_68_58);
pub const CHECK: Color32 = rgb(0x68_e4_be);
/// Bars for scrolling: at rest, under the pointer and held.
const BARS: [Color32; 3] = [rgb(0x56_61_72), rgb(0x6c_78_8b), rgb(0x82_90_a2)];
/// The tools' colors in the view.
pub const MINT: Color32 = rgb(0x66_e9_c2);
pub const CORAL: Color32 = rgb(0xff_8b_80);
pub const SKY: Color32 = rgb(0x90_c9_ff);
pub const GOLD: Color32 = rgb(0xff_cf_77);
pub const AXES: [Color32; 3] = [rgb(0xfb_7c_81), rgb(0x85_d6_98), rgb(0x70_aa_ff)];

/// What the wheel takes for a line of a list.
pub const LINE_HEIGHT: f32 = 20.0;

pub(super) const WEIGHTS: [u16; 6] = [400, 550, 600, 650, 700, 750];

/// Text of a size and weight. Weights are those in `WEIGHTS`.
pub fn font(size: f32, weight: u16) -> FontId {
    debug_assert!(WEIGHTS.contains(&weight));
    FontId::new(size, if weight == 400 { FontFamily::Proportional } else { family(weight) })
}
pub(super) fn family(weight: u16) -> FontFamily {
    FontFamily::Name(weight.to_string().into())
}

/// How far a notch of the wheel moves a list, as the user chose for all programs.
pub fn scroll_like_the_system(ctx: &egui::Context) {
    let lines = strata_platform::wheel_lines().unwrap_or(30).min(30);
    ctx.options_mut(|o| o.input_options.line_scroll_speed = LINE_HEIGHT * lines as f32);
}
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(super::fonts::definitions(&[]));
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        // One pass draws one frame, so movement is never applied twice.
        o.max_passes = std::num::NonZeroUsize::MIN;
        // Ctrl with plus, minus and 0 is no command of ours.
        o.zoom_with_keyboard = false;
        o.input_options.line_scroll_speed = LINE_HEIGHT * 3.0;
    });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Body, font(13.0, 400)),
            (TextStyle::Button, font(13.0, 550)),
            (TextStyle::Heading, font(15.0, 650)),
            (TextStyle::Small, font(12.0, 400)),
            (TextStyle::Monospace, font(13.0, 400)),
        ]
        .into();
        s.animation_time = 0.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.5;
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(10.0, 6.0);
        s.spacing.interact_size = Vec2::new(32.0, 30.0);
        s.spacing.icon_width = 16.0;
        s.spacing.icon_spacing = 8.0;
        s.spacing.menu_margin = 5.into();
        s.spacing.scroll.bar_width = 7.0;
        s.spacing.scroll.floating = false;
        s.spacing.scroll.foreground_color = false;
        s.spacing.scroll.fade.strength = 0.0;
        let v = &mut s.visuals;
        // Letters as strong as they are drawn, not bolder.
        v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Off;
        v.override_text_color = None;
        // Every control has its own colors for what cannot be used.
        v.disabled_alpha = 1.0;
        v.text_cursor.stroke.width = 1.0;
        v.window_fill = MENU;
        v.panel_fill = WINDOW;
        v.extreme_bg_color = FIELD;
        v.window_stroke = Stroke::new(1.0, MENU_LINE);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(6);
        v.selection.bg_fill = SELECTION;
        v.selection.stroke = Stroke::new(1.0, BRIGHT);
        v.warn_fg_color = GOLD;
        v.error_fg_color = PROBLEM;
        v.weak_text_color = Some(MUTED);
        v.popup_shadow =
            egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(90) };
        v.window_shadow =
            egui::Shadow { offset: [0, 12], blur: 36, spread: 0, color: Color32::from_black_alpha(120) };
        // `bar` is for scroll bars, the only thing here that egui draws in this color.
        let look = |w: &mut egui::style::WidgetVisuals, fill, line, text, bar| {
            w.bg_fill = bar;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, text);
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        };
        look(&mut v.widgets.noninteractive, WINDOW, LINE, TEXT, BARS[0]);
        look(&mut v.widgets.inactive, CONTROL, CONTROL_LINE, TEXT, BARS[0]);
        look(&mut v.widgets.hovered, CONTROL_HOVER, CONTROL_LINE, TEXT, BARS[1]);
        look(&mut v.widgets.active, CONTROL_PRESSED, CONTROL_LINE, TEXT, BARS[2]);
        look(&mut v.widgets.open, CONTROL_HOVER, CONTROL_LINE, TEXT, BARS[1]);
    });
}
