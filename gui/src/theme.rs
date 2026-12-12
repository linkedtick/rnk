//! Main-menu look-and-feel: the palette, cards and vector iconography of the
//! supplied `nibiru_rust_dashboard` source (dark charcoal + deep purple,
//! minimalist Material style), ported to the app's shared `Scheme` role map
//! so every screen (Dashboard, Logs, Accounts, Servers, Settings) paints with
//! the same colors. All glyphs are drawn with egui primitives (no assets
//! except the Minecraft icon PNG loaded by the Dashboard).

use std::sync::Mutex;

use eframe::egui;

use crate::screens::Tab;

/// Color roles the UI draws with (nibiru palette mapped onto M3-style names
/// so existing screens keep working unchanged).
#[derive(Clone, Copy)]
pub struct Scheme {
    pub primary: egui::Color32,
    pub on_primary: egui::Color32,
    pub primary_container: egui::Color32,
    pub on_primary_container: egui::Color32,
    pub secondary_container: egui::Color32,
    pub on_secondary_container: egui::Color32,
    /// Module-row fill when collapsed (ProtoHax `inversePrimary`).
    pub inverse_primary: egui::Color32,
    pub tertiary_container: egui::Color32,
    pub on_tertiary_container: egui::Color32,
    pub background: egui::Color32,
    pub on_background: egui::Color32,
    pub surface: egui::Color32,
    pub surface_container: egui::Color32,
    pub surface_container_high: egui::Color32,
    pub on_surface: egui::Color32,
    pub on_surface_variant: egui::Color32,
    pub outline: egui::Color32,
    pub outline_variant: egui::Color32,
    pub error: egui::Color32,
    pub on_error_container: egui::Color32,
    pub error_container: egui::Color32,
}

const fn rgb(hex: u32) -> egui::Color32 {
    egui::Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Nibiru palette (verbatim from `nibiru_rust_dashboard`).
pub mod palette {
    use super::rgb;
    /// Near-black background.
    pub const BACKGROUND: egui::Color32 = rgb(0x131016);
    /// Charcoal-purple card fill.
    pub const CARD: egui::Color32 = rgb(0x29232D);
    /// Card edge / secondary surface.
    pub const CARD_EDGE: egui::Color32 = rgb(0x2F2833);
    /// Bottom navigation fill.
    pub const NAV: egui::Color32 = rgb(0x27202A);
    /// Deep purple accent (Connect, pill, hovers).
    pub const PURPLE: egui::Color32 = rgb(0x69397F);
    /// Primary text.
    pub const TEXT: egui::Color32 = rgb(0xF2EDF4);
    /// Secondary text.
    pub const SECONDARY: egui::Color32 = rgb(0xC4BCC8);
    /// Warning / sign-in pink.
    pub const WARNING: egui::Color32 = rgb(0xE177BE);
    /// "Connected" state container (M3 tertiaryContainer role) for the FAB.
    pub const RUNNING: egui::Color32 = rgb(0x2E5D43);
    /// Dark stroke used inside the warning glyph.
    pub const ICON_DARK: egui::Color32 = rgb(0x372334);
}

pub fn dark() -> Scheme {
    Scheme {
        primary: palette::PURPLE,
        on_primary: palette::TEXT,
        primary_container: palette::PURPLE,
        on_primary_container: palette::TEXT,
        secondary_container: palette::CARD_EDGE,
        on_secondary_container: palette::SECONDARY,
        inverse_primary: lerp_color(palette::CARD_EDGE, palette::TEXT, 0.10),
        tertiary_container: palette::PURPLE,
        on_tertiary_container: palette::TEXT,
        background: palette::BACKGROUND,
        on_background: palette::TEXT,
        surface: palette::BACKGROUND,
        surface_container: palette::CARD,
        surface_container_high: palette::CARD_EDGE,
        on_surface: palette::TEXT,
        on_surface_variant: palette::SECONDARY,
        outline: rgb(0x9A92A2),
        outline_variant: palette::CARD_EDGE,
        error: palette::WARNING,
        on_error_container: palette::TEXT,
        error_container: palette::ICON_DARK,
    }
}

pub fn light() -> Scheme {
    Scheme {
        primary: rgb(0x6750A4),
        on_primary: rgb(0xFFFFFF),
        primary_container: rgb(0xEADDFF),
        on_primary_container: rgb(0x21005D),
        secondary_container: rgb(0xE8DEF8),
        on_secondary_container: rgb(0x1D1B20),
        inverse_primary: rgb(0xD0BCFF),
        tertiary_container: rgb(0xE8DEF8),
        on_tertiary_container: rgb(0x332D41),
        background: rgb(0xFEf7FF),
        on_background: rgb(0x1D1B20),
        surface: rgb(0xFEf7FF),
        surface_container: rgb(0xECE6F0),
        surface_container_high: rgb(0xE6E0E9),
        on_surface: rgb(0x1D1B20),
        on_surface_variant: rgb(0x49454F),
        outline: rgb(0x79747E),
        outline_variant: rgb(0xCAC4D0),
        error: rgb(0xB3261E),
        on_error_container: rgb(0x601410),
        error_container: rgb(0xF9DEDC),
    }
}

static SCHEME: Mutex<Scheme> = Mutex::new(Scheme {
    // Placeholder until the first apply_theme call; nibiru dark baseline.
    primary: rgb(0x69397F),
    on_primary: rgb(0xF2EDF4),
    primary_container: rgb(0x69397F),
    on_primary_container: rgb(0xF2EDF4),
    secondary_container: rgb(0x2F2833),
    on_secondary_container: rgb(0xC4BCC8),
    inverse_primary: rgb(0x3E3745),
    tertiary_container: rgb(0x69397F),
    on_tertiary_container: rgb(0xF2EDF4),
    background: rgb(0x131016),
    on_background: rgb(0xF2EDF4),
    surface: rgb(0x131016),
    surface_container: rgb(0x29232D),
    surface_container_high: rgb(0x2F2833),
    on_surface: rgb(0xF2EDF4),
    on_surface_variant: rgb(0xC4BCC8),
    outline: rgb(0x9A92A2),
    outline_variant: rgb(0x2F2833),
    error: rgb(0xE177BE),
    on_error_container: rgb(0xF2EDF4),
    error_container: rgb(0x372334),
});

pub fn scheme() -> Scheme {
    *SCHEME.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_scheme(s: Scheme) {
    *SCHEME.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// Applies the nibiru dark palette to egui visuals and stores the role map
/// the screens paint with (mirrors `NibiruApp::update`'s `set_visuals`).
pub fn apply_theme(ctx: &egui::Context, dark_theme: bool) {
    // Material You first (Android 12+, wallpaper palette — the ProtoHax
    // look), fixed nibiru/M3 palette as the fallback.
    let s = crate::dynamic_theme::dynamic_scheme(dark_theme)
        .unwrap_or_else(|| if dark_theme { dark() } else { light() });
    set_scheme(s);

    let mut visuals = if dark_theme {
        let mut v = egui::Visuals::dark();
        v.panel_fill = s.background;
        v.window_fill = s.surface_container;
        v.override_text_color = Some(s.on_surface);
        v.widgets.noninteractive.bg_fill = s.surface_container;
        v.widgets.inactive.bg_fill = s.surface_container;
        v.widgets.hovered.bg_fill = s.primary;
        v.widgets.active.bg_fill = s.primary;
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.window_shadow = egui::epaint::Shadow::NONE;
        v
    } else {
        let mut v = egui::Visuals::light();
        v.panel_fill = s.surface_container;
        v.window_fill = s.surface_container_high;
        v.override_text_color = Some(s.on_surface);
        v.widgets.noninteractive.bg_fill = s.surface_container_high;
        v.widgets.inactive.bg_fill = s.surface_container_high;
        v.widgets.hovered.bg_fill = s.primary_container;
        v.widgets.active.bg_fill = s.primary;
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.window_shadow = egui::epaint::Shadow::NONE;
        v
    };
    visuals.selection.bg_fill = s.primary;
    visuals.selection.stroke = egui::Stroke::new(1.0, s.on_primary);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size = egui::vec2(40.0, 32.0);
    style.spacing.slider_width = 180.0;
    ctx.set_style(style);
}

/// Nibiru card frame: charcoal-purple fill, hairline edge, radius17,16dp
/// padding, full available width (the central panel provides the12dp gutter).
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    ui.add_space(10.0);
    // Material3 `Card`: flat,12dp corners, tonal fill — the ProtoHax look
    // (outer padding 18,10 → this frame's10 before +10 after = the20dp
    // inter-card gap their `padding(18.dp, 10.dp)` produces).
    let out = egui::Frame::none()
        .fill(scheme().surface_container)
        .rounding(12.0)
        .inner_margin(egui::Margin::same(15.0))
        .show(ui, add);
    ui.add_space(10.0);
    out
}

/// Readable text color for a given fill — the Modules menu rows flip
/// between `inversePrimary` and `primary`, so the label must adapt.
pub fn contrast_text(fill: egui::Color32) -> egui::Color32 {
    let lum =
        0.2126 * fill.r() as f32 + 0.7152 * fill.g() as f32 + 0.0722 * fill.b() as f32;
    if lum > 140.0 {
        rgb(0x1D1B20)
    } else {
        palette::TEXT
    }
}

/// Multiplies a color's alpha (premultiplied-safe) — used for fade-ins.
pub fn with_alpha(c: egui::Color32, a: f32) -> egui::Color32 {
    let a = a.clamp(0.0, 1.0);
    egui::Color32::from_rgba_premultiplied(
        ((c.r() as f32) * a) as u8,
        ((c.g() as f32) * a) as u8,
        ((c.b() as f32) * a) as u8,
        ((c.a() as f32) * a) as u8,
    )
}

/// Linear RGB blend between two colors — smooth tab/pill transitions.
pub fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Flat text button (transparent fill, secondary label; the global visuals
/// give it a purple hover).
pub fn text_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let s = scheme();
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(s.on_surface_variant).size(14.0))
            .fill(egui::Color32::TRANSPARENT),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Filled purple button (primary-container) for the primary actions.
pub fn tonal_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let s = scheme();
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(s.on_primary_container).size(14.0))
            .fill(s.primary_container)
            .rounding(16.0),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Nibiru tab iconography (home / document / people / gear) drawn inside
/// `rect`; `selected` switches the home glyph to its filled form.
pub fn paint_tab_icon(
    painter: &egui::Painter,
    tab: Tab,
    rect: egui::Rect,
    color: egui::Color32,
    selected: bool,
) {
    let s = egui::Stroke::new(2.0, color);
    match tab {
        Tab::Dashboard => home_icon(painter, rect, color, selected),
        Tab::Logs => {
            let r = rect.shrink(5.0);
            painter.rect_stroke(r, egui::Rounding::same(2.0), s);
            for y in [r.top() + 7.0, r.top() + 13.0, r.top() + 19.0] {
                painter.line_segment(
                    [egui::pos2(r.left() + 5.0, y), egui::pos2(r.right() - 5.0, y)],
                    s,
                );
            }
        }
        Tab::Accounts => {
            painter.circle_stroke(
                egui::pos2(rect.center().x - 5.0, rect.top() + 9.0),
                5.0,
                s,
            );
            painter.circle_stroke(
                egui::pos2(rect.center().x + 8.0, rect.top() + 11.0),
                4.0,
                s,
            );
            painter.add(egui::epaint::Shape::line(
                vec![
                    egui::pos2(rect.left() + 3.0, rect.bottom() - 5.0),
                    egui::pos2(rect.left() + 5.0, rect.bottom() - 12.0),
                    egui::pos2(rect.center().x - 5.0, rect.bottom() - 15.0),
                    egui::pos2(rect.center().x + 2.0, rect.bottom() - 12.0),
                    egui::pos2(rect.center().x + 4.0, rect.bottom() - 5.0),
                ],
                s,
            ));
            painter.add(egui::epaint::Shape::line(
                vec![
                    egui::pos2(rect.center().x + 4.0, rect.bottom() - 11.0),
                    egui::pos2(rect.right() - 2.0, rect.bottom() - 6.0),
                ],
                s,
            ));
        }
        Tab::Settings => {
            painter.circle_stroke(rect.center(), 8.0, s);
            painter.circle_filled(rect.center(), 3.0, color);
            for angle in 0..8 {
                let a = angle as f32 * std::f32::consts::TAU / 8.0;
                let inner = rect.center() + egui::vec2(a.cos(), a.sin()) * 10.0;
                let outer = rect.center() + egui::vec2(a.cos(), a.sin()) * 14.0;
                painter.line_segment([inner, outer], egui::Stroke::new(3.0, color));
            }
        }
        Tab::Servers => {
            // Server rack: two stacked units with status dots.
            let c = rect.center();
            let (w, h) = (rect.width() * 0.44, rect.height() * 0.44);
            let unit_h = h * 0.7;
            for i in 0..2 {
                let r = egui::Rect::from_center_size(
                    egui::pos2(c.x, c.y - h * 0.55 + i as f32 * (unit_h + 3.0)),
                    egui::vec2(w * 2.0, unit_h),
                );
                painter.rect_stroke(r, 3.0, s);
                painter.circle_filled(egui::pos2(r.left() + 6.0, r.center().y), 1.6, color);
            }
        }
    }
}

/// Nibiru home glyph: outlined or filled depending on selection.
fn home_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, filled: bool) {
    let c = rect.center();
    let roof = vec![
        egui::pos2(c.x, rect.top() + 2.0),
        egui::pos2(rect.right() - 2.0, c.y - 1.0),
        egui::pos2(rect.left() + 2.0, c.y - 1.0),
    ];
    if filled {
        painter.add(egui::epaint::Shape::convex_polygon(
            roof,
            color,
            egui::Stroke::NONE,
        ));
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + 6.0, c.y - 1.0),
                egui::pos2(rect.right() - 6.0, rect.bottom() - 2.0),
            ),
            1.0,
            color,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(c.x - 3.0, rect.bottom() - 11.0),
                egui::vec2(6.0, 9.0),
            ),
            0.5,
            rgb(0x492D50),
        );
    } else {
        painter.add(egui::epaint::Shape::closed_line(
            roof,
            egui::Stroke::new(2.0, color),
        ));
        painter.line_segment(
            [
                egui::pos2(rect.left() + 5.0, c.y - 1.0),
                egui::pos2(rect.left() + 5.0, rect.bottom() - 2.0),
            ],
            egui::Stroke::new(2.0, color),
        );
        painter.line_segment(
            [
                egui::pos2(rect.right() - 5.0, c.y - 1.0),
                egui::pos2(rect.right() - 5.0, rect.bottom() - 2.0),
            ],
            egui::Stroke::new(2.0, color),
        );
        painter.line_segment(
            [
                egui::pos2(rect.left() + 5.0, rect.bottom() - 2.0),
                egui::pos2(rect.right() - 5.0, rect.bottom() - 2.0),
            ],
            egui::Stroke::new(2.0, color),
        );
    }
}

/// Nibiru warning glyph: pink triangle with a dark exclamation mark.
pub fn warning_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let points = vec![
        egui::pos2(c.x, rect.top() + 1.0),
        egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0),
        egui::pos2(rect.left() + 1.0, rect.bottom() - 1.0),
    ];
    painter.add(egui::epaint::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    painter.line_segment(
        [
            egui::pos2(c.x, c.y - 7.0),
            egui::pos2(c.x, c.y + 3.0),
        ],
        egui::Stroke::new(2.5, palette::ICON_DARK),
    );
    painter.circle_filled(egui::pos2(c.x, c.y + 9.0), 1.7, palette::ICON_DARK);
}

/// Nibiru isometric grass block with restrained pixel detailing.
pub fn grass_block_icon(painter: &egui::Painter, rect: egui::Rect) {
    let x = rect.left() + 2.0;
    let y = rect.top() + 4.0;
    let w = rect.width() - 4.0;
    let h = rect.height() - 8.0;
    let top = vec![
        egui::pos2(x + w * 0.50, y),
        egui::pos2(x + w, y + h * 0.23),
        egui::pos2(x + w * 0.50, y + h * 0.47),
        egui::pos2(x, y + h * 0.23),
    ];
    let left = vec![
        egui::pos2(x, y + h * 0.23),
        egui::pos2(x + w * 0.50, y + h * 0.47),
        egui::pos2(x + w * 0.50, y + h),
        egui::pos2(x, y + h * 0.72),
    ];
    let right = vec![
        egui::pos2(x + w * 0.50, y + h * 0.47),
        egui::pos2(x + w, y + h * 0.23),
        egui::pos2(x + w, y + h * 0.72),
        egui::pos2(x + w * 0.50, y + h),
    ];
    painter.add(egui::epaint::Shape::convex_polygon(
        top,
        rgb(0x5CAE3E),
        egui::Stroke::NONE,
    ));
    painter.add(egui::epaint::Shape::convex_polygon(
        left,
        rgb(0x704D30),
        egui::Stroke::NONE,
    ));
    painter.add(egui::epaint::Shape::convex_polygon(
        right,
        rgb(0x4E3424),
        egui::Stroke::NONE,
    ));
    for (dx, dy, color) in [
        (0.16, 0.42, rgb(0x895E37)),
        (0.32, 0.62, rgb(0x536F30)),
        (0.17, 0.72, rgb(0x5C3E27)),
        (0.68, 0.62, rgb(0x704C2B)),
        (0.83, 0.46, rgb(0x3E5D2A)),
    ] {
        let px = x + w * dx;
        let py = y + h * dy;
        painter.rect_filled(
            egui::Rect::from_min_size(egui::pos2(px, py), egui::vec2(4.0, 4.0)),
            0.0,
            color,
        );
    }
}

/// Nibiru link glyph for the Connect button (two interlocking rings).
pub fn link_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let center = rect.center();
    let stroke = egui::Stroke::new(2.4, color);
    painter.circle_stroke(egui::pos2(center.x - 5.0, center.y + 4.0), 6.0, stroke);
    painter.circle_stroke(egui::pos2(center.x + 5.0, center.y - 4.0), 6.0, stroke);
    painter.line_segment(
        [
            egui::pos2(center.x - 4.0, center.y + 3.0),
            egui::pos2(center.x + 4.0, center.y - 3.0),
        ],
        egui::Stroke::new(3.0, color),
    );
}

/// Circle-with-check glyph for the signed-in account status card.
pub fn check_circle_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    painter.circle_stroke(c, r, egui::Stroke::new(2.4, color));
    let (dx, dy) = (r * 0.52, r * 0.06);
    painter.add(egui::epaint::Shape::line(
        vec![
            egui::pos2(c.x - dx, c.y - dy),
            egui::pos2(c.x - dx * 0.15, c.y + dy + r * 0.42),
            egui::pos2(c.x + dx, c.y - dy - r * 0.34),
        ],
        egui::Stroke::new(2.6, color),
    ));
}

/// Arc spinner for the "Connecting…" button state.
pub fn spinner(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, angle: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let pts: Vec<egui::Pos2> = (0..18)
        .map(|i| {
            let a = angle + i as f32 / 17.0 * std::f32::consts::TAU * 0.75;
            egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect();
    painter.add(egui::epaint::Shape::line(
        pts,
        egui::Stroke::new(2.6, color),
    ));
}

/// Small filled dot used for status chips.
pub fn status_dot(painter: &egui::Painter, pos: egui::Pos2, color: egui::Color32, radius: f32) {
    painter.circle_filled(pos, radius, color);
}

/// App-bar action glyphs.
#[derive(Clone, Copy)]
pub enum ActionIcon {
    Add,
    Refresh,
    Dots,
    Clear,
}

/// A circular icon-only button (kept for future app-bar use).
pub fn icon_button(ui: &mut egui::Ui, kind: ActionIcon) -> egui::Response {
    let s = scheme();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::click());
    let painter = ui.painter();
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(rect, 18.0, s.on_surface.gamma_multiply(0.10));
    }
    let c = rect.center();
    let color = s.on_surface_variant;
    let stroke = egui::Stroke::new(2.0, color);
    match kind {
        ActionIcon::Add => {
            painter.line_segment([egui::pos2(c.x - 8.0, c.y), egui::pos2(c.x + 8.0, c.y)], stroke);
            painter.line_segment([egui::pos2(c.x, c.y - 8.0), egui::pos2(c.x, c.y + 8.0)], stroke);
        }
        ActionIcon::Refresh => {
            let r = 8.0;
            let pts: Vec<egui::Pos2> = (0..20)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2
                        + (i as f32 / 19.0) * std::f32::consts::TAU * 0.85;
                    egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            painter.add(egui::epaint::Shape::line(pts, stroke));
            let a_end = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * 0.85;
            let end = egui::pos2(c.x + r * a_end.cos(), c.y + r * a_end.sin());
            let dir = egui::vec2(-a_end.sin(), a_end.cos());
            let tip = end + dir * 5.0;
            let wing = egui::vec2(-dir.y, dir.x) * 4.0;
            painter.add(egui::epaint::Shape::line(vec![tip, end + wing], stroke));
            painter.add(egui::epaint::Shape::line(vec![tip, end - wing], stroke));
        }
        ActionIcon::Dots => {
            for dx in [-7.0f32, 0.0, 7.0] {
                painter.circle_filled(egui::pos2(c.x + dx, c.y), 2.2, color);
            }
        }
        ActionIcon::Clear => {
            painter.line_segment(
                [egui::pos2(c.x - 7.0, c.y - 7.0), egui::pos2(c.x + 7.0, c.y + 7.0)],
                stroke,
            );
            painter.line_segment(
                [egui::pos2(c.x + 7.0, c.y - 7.0), egui::pos2(c.x - 7.0, c.y + 7.0)],
                stroke,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
