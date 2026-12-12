//! Material 3 look-and-feel matching the reference app (ProtoHax):
//! dynamic-ish M3 color roles, card styling, and the bottom navigation
//! iconography — all drawn with egui primitives (no external assets).

use std::sync::Mutex;

use eframe::egui;

use crate::screens::Tab;

/// Material 3 color roles the UI draws with.
#[derive(Clone, Copy)]
pub struct Scheme {
    pub primary: egui::Color32,
    pub on_primary: egui::Color32,
    pub primary_container: egui::Color32,
    pub on_primary_container: egui::Color32,
    pub secondary_container: egui::Color32,
    pub on_secondary_container: egui::Color32,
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

pub fn dark() -> Scheme {
    Scheme {
        primary: rgb(0xD0BCFF),
        on_primary: rgb(0x381E72),
        primary_container: rgb(0x4F378B),
        on_primary_container: rgb(0xEADDFF),
        secondary_container: rgb(0x4A4458),
        on_secondary_container: rgb(0xE8DEF8),
        tertiary_container: rgb(0x625B71),
        on_tertiary_container: rgb(0xE8DEF8),
        background: rgb(0x1C1B1F),
        on_background: rgb(0xE6E0E9),
        surface: rgb(0x1C1B1F),
        surface_container: rgb(0x211F26),
        surface_container_high: rgb(0x2B2930),
        on_surface: rgb(0xE6E0E9),
        on_surface_variant: rgb(0xCAC4D0),
        outline: rgb(0x938F99),
        outline_variant: rgb(0x49454F),
        error: rgb(0xF2B8B5),
        on_error_container: rgb(0xF9DEDC),
        error_container: rgb(0x8C1D18),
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
    // Placeholder until the first apply_theme call; dark M3 baseline.
    primary: rgb(0xD0BCFF),
    on_primary: rgb(0x381E72),
    primary_container: rgb(0x4F378B),
    on_primary_container: rgb(0xEADDFF),
    secondary_container: rgb(0x4A4458),
    on_secondary_container: rgb(0xE8DEF8),
    tertiary_container: rgb(0x625B71),
    on_tertiary_container: rgb(0xE8DEF8),
    background: rgb(0x1C1B1F),
    on_background: rgb(0xE6E0E9),
    surface: rgb(0x1C1B1F),
    surface_container: rgb(0x211F26),
    surface_container_high: rgb(0x2B2930),
    on_surface: rgb(0xE6E0E9),
    on_surface_variant: rgb(0xCAC4D0),
    outline: rgb(0x938F99),
    outline_variant: rgb(0x49454F),
    error: rgb(0xF2B8B5),
    on_error_container: rgb(0xF9DEDC),
    error_container: rgb(0x8C1D18),
});

pub fn scheme() -> Scheme {
    *SCHEME.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_scheme(s: Scheme) {
    *SCHEME.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// Applies the M3 dark/light palette to egui visuals and stores the role
/// map the screens paint with.
pub fn apply_theme(ctx: &egui::Context, dark_theme: bool) {
    let s = if dark_theme { dark() } else { light() };
    set_scheme(s);

    let mut visuals = if dark_theme {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = s.surface_container;
    visuals.window_fill = s.surface_container_high;
    visuals.extreme_bg_color = if dark_theme { rgb(0x16151A) } else { rgb(0xE8E2EC) };
    visuals.faint_bg_color = s.surface_container_high;
    visuals.override_text_color = Some(s.on_surface);
    visuals.selection.bg_fill = s.primary;
    visuals.selection.stroke = egui::Stroke::new(1.0, s.on_primary);
    visuals.widgets.noninteractive.bg_fill = s.surface_container_high;
    visuals.widgets.inactive.bg_fill = s.surface_container_high;
    visuals.widgets.inactive.weak_bg_fill = s.surface_container_high;
    visuals.widgets.hovered.bg_fill = s.surface_container_high;
    visuals.widgets.active.bg_fill = s.primary_container;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size = egui::vec2(40.0, 32.0);
    style.spacing.slider_width = 180.0;
    ctx.set_style(style);
}

/// Material card: rounded12, surface-container fill,15dp inner padding,
/// full available width with the reference's18/10 outer gutter.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let avail = ui.available_width();
    ui.add_space(10.0);
    let r = ui.horizontal(|ui| {
        ui.add_space(18.0);
        ui.set_min_width((avail - 36.0).max(160.0));
        egui::Frame::none()
            .fill(scheme().surface_container)
            .rounding(16.0)
            .inner_margin(egui::Margin::symmetric(16.0, 16.0))
            .show(ui, add)
    });
    r.inner
}

/// Text button in the M3 text-button style (primary color, no fill).
pub fn text_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let s = scheme();
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(s.primary).size(14.0))
            .fill(egui::Color32::TRANSPARENT),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Filled tonal button (primary-container) used for the FAB and primary
/// actions.
pub fn tonal_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let s = scheme();
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(s.on_primary_container).size(14.0))
            .fill(s.primary_container)
            .rounding(16.0),
    )
}

/// Draws one of the five navigation icons inside `rect`.
pub fn paint_tab_icon(painter: &egui::Painter, tab: Tab, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(2.0, color);
    let c = rect.center();
    let (w, h) = (rect.width() * 0.44, rect.height() * 0.44);
    match tab {
        Tab::Dashboard => {
            // House: roof + body.
            let roof = vec![
                egui::pos2(c.x - w, c.y),
                egui::pos2(c.x, c.y - h),
                egui::pos2(c.x + w, c.y),
            ];
            painter.add(egui::epaint::PathShape::line(roof, stroke));
            painter.rect_stroke(
                egui::Rect::from_center_size(
                    egui::pos2(c.x, c.y + h * 0.35),
                    egui::vec2(w * 1.5, h * 1.1),
                ),
                2.0,
                stroke,
            );
        }
        Tab::Servers => {
            // Server rack: two stacked units with status dots.
            let unit_h = h * 0.7;
            for i in 0..2 {
                let r = egui::Rect::from_center_size(
                    egui::pos2(c.x, c.y - h * 0.55 + i as f32 * (unit_h + 3.0)),
                    egui::vec2(w * 2.0, unit_h),
                );
                painter.rect_stroke(r, 3.0, stroke);
                painter.circle_filled(
                    egui::pos2(r.left() + 6.0, r.center().y),
                    1.6,
                    color,
                );
            }
        }
        Tab::Accounts => {
            // Person: head + shoulders.
            painter.circle_stroke(
                egui::pos2(c.x, c.y - h * 0.45),
                w * 0.42,
                stroke,
            );
            painter.add(egui::epaint::PathShape::line(
                vec![
                    egui::pos2(c.x - w * 0.75, c.y + h * 0.85),
                    egui::pos2(c.x - w * 0.45, c.y + h * 0.15),
                    egui::pos2(c.x + w * 0.45, c.y + h * 0.15),
                    egui::pos2(c.x + w * 0.75, c.y + h * 0.85),
                ],
                stroke,
            ));
        }
        Tab::Logs => {
            // Document with lines.
            let r = egui::Rect::from_center_size(c, egui::vec2(w * 1.7, h * 2.0));
            painter.rect_stroke(r, 2.0, stroke);
            for i in 0..3 {
                let y = r.top() + 5.0 + i as f32 * 5.0;
                painter.line_segment(
                    [egui::pos2(r.left() + 4.0, y), egui::pos2(r.right() - 4.0, y)],
                    stroke,
                );
            }
        }
        Tab::Settings => {
            // Sliders: three lines with knobs.
            for i in 0..3 {
                let y = c.y - h * 0.7 + i as f32 * (h * 0.7);
                painter.line_segment(
                    [egui::pos2(c.x - w, y), egui::pos2(c.x + w, y)],
                    stroke,
                );
                let kx = c.x + match i {
                    0 => -w * 0.3,
                    1 => w * 0.45,
                    _ => -w * 0.05,
                };
                painter.circle_filled(egui::pos2(kx, y), 3.2, color);
            }
        }
    }
}

/// Small filled dot used for status chips.
pub fn status_dot(painter: &egui::Painter, pos: egui::Pos2, color: egui::Color32, radius: f32) {
    painter.circle_filled(pos, radius, color);
}

/// Chain/link glyph for the Connect FAB (two interlocking oval links).
pub fn chain_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(2.2, color);
    let c = rect.center();
    let a = rect.width() * 0.34; // ellipse semi-major
    let b = rect.width() * 0.17; // ellipse semi-minor
    let rot: f32 = std::f32::consts::FRAC_PI_4; //45 degrees
    let (sr, cr) = (rot.sin(), rot.cos());
    let oval = |center: egui::Pos2, scale: f32| -> Vec<egui::Pos2> {
        (0..=26)
            .map(|i| {
                let t = i as f32 / 26.0 * std::f32::consts::TAU;
                let (ex, ey) = (a * scale * t.cos(), b * scale * t.sin());
                let (rx, ry) = (ex * cr - ey * sr, ex * sr + ey * cr);
                egui::pos2(center.x + rx, center.y + ry)
            })
            .collect()
    };
    let off = a * 0.62;
    let (dx, dy) = (off * cr, off * sr);
    painter.add(egui::epaint::PathShape::line(
        oval(egui::pos2(c.x - dx, c.y - dy), 1.0),
        stroke,
    ));
    painter.add(egui::epaint::PathShape::line(
        oval(egui::pos2(c.x + dx, c.y + dy), 1.0),
        stroke,
    ));
}

/// Simplified Minecraft grass-block icon (isometric cube) for the
/// Detected Application card — drawn with primitives, no assets.
pub fn grass_block_icon(painter: &egui::Painter, rect: egui::Rect) {
    let cx = rect.center().x;
    let top = rect.top() + rect.height() * 0.06;
    let hw = rect.width() * 0.46;
    let hh = rect.height() * 0.22;
    let face = rect.height() * 0.40;
    let mid_y = top + hh;

    // Left face (darker dirt).
    painter.add(egui::epaint::PathShape {
        points: vec![
            egui::pos2(cx - hw, mid_y),
            egui::pos2(cx, mid_y + hh),
            egui::pos2(cx, mid_y + hh + face),
            egui::pos2(cx - hw, mid_y + face),
        ],
        closed: true,
        fill: egui::Color32::from_rgb(0x6D4C33),
        stroke: egui::Stroke::NONE,
    });
    // Right face (lighter dirt).
    painter.add(egui::epaint::PathShape {
        points: vec![
            egui::pos2(cx + hw, mid_y),
            egui::pos2(cx, mid_y + hh),
            egui::pos2(cx, mid_y + hh + face),
            egui::pos2(cx + hw, mid_y + face),
        ],
        closed: true,
        fill: egui::Color32::from_rgb(0x8D6547),
        stroke: egui::Stroke::NONE,
    });
    // Top face (grass).
    painter.add(egui::epaint::PathShape {
        points: vec![
            egui::pos2(cx, top),
            egui::pos2(cx + hw, mid_y),
            egui::pos2(cx, mid_y + hh),
            egui::pos2(cx - hw, mid_y),
        ],
        closed: true,
        fill: egui::Color32::from_rgb(0x77B255),
        stroke: egui::Stroke::NONE,
    });
}

/// Circle-with-check glyph for the signed-in account status card.
pub fn check_circle_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    painter.circle_stroke(c, r, egui::Stroke::new(2.4, color));
    let (dx, dy) = (r * 0.52, r * 0.06);
    painter.add(egui::epaint::PathShape::line(
        vec![
            egui::pos2(c.x - dx, c.y - dy),
            egui::pos2(c.x - dx * 0.15, c.y + dy + r * 0.42),
            egui::pos2(c.x + dx, c.y - dy - r * 0.34),
        ],
        egui::Stroke::new(2.6, color),
    ));
}

/// Arc spinner for the "Connecting…" FAB state.
pub fn spinner(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, angle: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let pts: Vec<egui::Pos2> = (0..18)
        .map(|i| {
            let a = angle + i as f32 / 17.0 * std::f32::consts::TAU * 0.75;
            egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect();
    painter.add(egui::epaint::PathShape::line(
        pts,
        egui::Stroke::new(2.6, color),
    ));
}

/// App-bar action glyphs.
#[derive(Clone, Copy)]
pub enum ActionIcon {
    Add,
    Refresh,
    Dots,
    Clear,
}

/// A circular icon-only button for the top app bar.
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
            // Circular arrow: near-full circle + arrowhead.
            let r = 8.0;
            let pts: Vec<egui::Pos2> = (0..20)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2
                        + (i as f32 / 19.0) * std::f32::consts::TAU * 0.85;
                    egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            painter.add(egui::epaint::PathShape::line(pts, stroke));
            // Arrowhead at the end of the arc.
            let a_end = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * 0.85;
            let end = egui::pos2(c.x + r * a_end.cos(), c.y + r * a_end.sin());
            let dir = egui::vec2(-a_end.sin(), a_end.cos());
            let norm = egui::vec2(dir.x, dir.y);
            let tip = end + norm * 5.0;
            let wing = egui::vec2(-norm.y, norm.x) * 4.0;
            painter.add(egui::epaint::PathShape::line(
                vec![tip, end + wing],
                stroke,
            ));
            painter.add(egui::epaint::PathShape::line(
                vec![tip, end - wing],
                stroke,
            ));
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
