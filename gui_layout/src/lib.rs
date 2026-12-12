//! Layout-contract math for the Nibiru main-menu bottom stack.
//!
//! The app builds its bottom UI with egui `TopBottomPanel`s (navigation first,
//! then the Connect strip, then the central content), exactly as the supplied
//! `nibiru_rust_dashboard` source does. This crate pins the geometry those
//! panels must produce and proves it across a range of device screen sizes:
//!
//! ```text
//! screen top  ── status inset (overlay,26px)
//!              ── content (central panel, margin top18)
//! strip top   ── Connect strip 58px: [ ···        ( Connect ) ] right12
//! nav top     ── bottom navigation 102px: [ Dashboard | Logs | Accounts | Settings ]
//! screen end  ──
//! ```

/// Bottom navigation panel height (nibiru `exact_height`).
pub const NAV_HEIGHT: f32 = 102.0;
/// Connect strip panel height (nibiru `exact_height`).
pub const STRIP_HEIGHT: f32 = 58.0;
/// Connect strip inner margins (left, right, top, bottom).
pub const STRIP_MARGIN: (f32, f32, f32, f32) = (12.0, 12.0, 0.0, 12.0);
/// Bottom navigation inner margins (left, right, top, bottom).
pub const NAV_MARGIN: (f32, f32, f32, f32) = (8.0, 8.0, 8.0, 10.0);
/// Connect button minimum size (nibiru `button_size`); width grows for
/// longer labels ("Disconnect") but never shrinks below this.
pub const BUTTON_MIN_W: f32 = 105.0;
pub const BUTTON_H: f32 = 44.0;
/// Selected-tab pill size.
pub const PILL_W: f32 = 72.0;
pub const PILL_H: f32 = 32.0;
/// Central panel inner margins (left, right, top, bottom).
pub const CONTENT_MARGIN: (f32, f32, f32, f32) = (12.0, 12.0, 18.0, 4.0);
/// Fake status inset drawn at the top of the screen.
pub const STATUS_HEIGHT: f32 = 26.0;
/// Default `item_spacing.x` egui applies between nav cells.
pub const ITEM_SPACING: f32 = 8.0;

/// Resolved geometry of the bottom stack for one screen size.
/// Coordinates are egui screen coordinates (origin top-left, y grows down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BottomStack {
    pub screen_w: f32,
    pub screen_h: f32,
    /// Top edge of the central content area (= top of the Connect strip).
    pub content_bottom: f32,
    pub strip_top: f32,
    pub nav_top: f32,
    /// Connect button rect `(x, y, w, h)` inside the strip.
    pub button: (f32, f32, f32, f32),
    /// Equal width of each of the four nav cells.
    pub nav_cell_w: f32,
}

/// Compute the bottom stack for a screen size. Mirrors how egui's
/// `TopBottomPanel`s partition the screen: navigation flush to the bottom,
/// the Connect strip directly above it, content above that.
pub fn bottom_stack(screen_w: f32, screen_h: f32) -> BottomStack {
    let nav_top = screen_h - NAV_HEIGHT;
    let strip_top = nav_top - STRIP_HEIGHT;

    // The strip lays its single button out right-to-left, vertically centred
    // in the inner area (height - top margin - bottom margin).
    let button_w = BUTTON_MIN_W.max(BUTTON_MIN_W);
    let inner_top = strip_top + STRIP_MARGIN.2;
    let inner_h = STRIP_HEIGHT - STRIP_MARGIN.2 - STRIP_MARGIN.3;
    let button_y = inner_top + (inner_h - BUTTON_H) / 2.0;
    let button_x = screen_w - STRIP_MARGIN.1 - button_w;
    let button = (button_x, button_y, button_w, BUTTON_H);

    // Nav: `margin.left/right` reserved, four equal cells split the rest.
    let cell_w = (screen_w - NAV_MARGIN.0 - NAV_MARGIN.1 - 3.0 * ITEM_SPACING) / 4.0;

    BottomStack {
        screen_w,
        screen_h,
        content_bottom: strip_top,
        strip_top,
        nav_top,
        button,
        nav_cell_w: cell_w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Device screen sizes from small phones to large tablets.
    const SIZES: [(f32, f32); 7] = [
        (320.0, 480.0),
        (360.0, 640.0),
        (393.0, 852.0),
        (411.0, 914.0),
        (720.0, 1560.0),
        (1080.0, 2400.0),
        (1440.0, 3200.0),
    ];

    /// Every part of the stack fits the screen: content above strip above
    /// nav, button fully inside the strip with the reference margins.
    #[test]
    fn stack_is_ordered_and_in_bounds_on_all_sizes() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            assert!(s.content_bottom > 0.0, "content bottom on {w}x{h}");
            assert_eq!(s.content_bottom, s.strip_top);
            // y grows downward: the strip sits above the nav, so its top
            // edge has the smaller y coordinate.
            assert!(s.strip_top < s.nav_top, "strip above nav on {w}x{h}");
            assert!(s.nav_top >= NAV_HEIGHT, "nav fits on {w}x{h}");
            // The whole bottom stack leaves room for the cards above it.
            assert!(
                s.strip_top >= 120.0,
                "content area too small on {w}x{h}: {}",
                s.strip_top
            );

            let (bx, by, bw, bh) = s.button;
            assert!(bw >= BUTTON_MIN_W && bh == BUTTON_H, "button size");
            // Fully inside the strip.
            assert!(by >= s.strip_top, "button below strip top on {w}x{h}");
            assert!(
                by + bh <= s.strip_top + STRIP_HEIGHT,
                "button above strip bottom on {w}x{h}"
            );
            // Reference spacing: right margin and gap above the navigation.
            let right_margin = w - (bx + bw);
            assert!(
                (right_margin - STRIP_MARGIN.1).abs() < 0.01,
                "right margin on {w}x{h}: {right_margin}"
            );
            let gap = s.nav_top - (by + bh);
            assert!(
                gap >= 12.0 && gap <= 24.0,
                "gap above nav on {w}x{h}: {gap}"
            );
            // Never overlapping the navigation.
            assert!(by + bh < s.nav_top, "button above nav on {w}x{h}");
        }
    }

    /// Four nav cells are equal, fill the nav width (minus margins/spacing)
    /// and stay wide enough for their labels on every size.
    #[test]
    fn nav_cells_are_equal_and_label_sized() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            let used = s.nav_cell_w * 4.0 + ITEM_SPACING * 3.0 + NAV_MARGIN.0 + NAV_MARGIN.1;
            assert!(
                (used - w).abs() < 0.01,
                "cells fill width on {w}x{h}: {used} vs {w}"
            );
            // "Dashboard" at11.5pt ≈ 56px plus breathing room.
            assert!(
                s.nav_cell_w >= 56.0,
                "cell too narrow on {w}x{h}: {}",
                s.nav_cell_w
            );
        }
    }

    /// The Connect button sits at the bottom-right of the strip — never at
    /// the absolute screen bottom and never under the navigation.
    #[test]
    fn connect_button_is_bottom_right_above_nav() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            let (bx, by, bw, bh) = s.button;
            // Bottom-right quadrant of the strip area.
            assert!(bx + bw > w * 0.5, "button on the right on {w}x{h}");
            assert!(by + bh > s.strip_top + STRIP_HEIGHT * 0.5);
            // Relative, not absolute: its distance from the screen bottom is
            // exactly nav + strip margins.
            let from_bottom = h - (by + bh);
            assert!(
                (from_bottom - (NAV_HEIGHT + STRIP_MARGIN.3 + (STRIP_HEIGHT - STRIP_MARGIN.2 - STRIP_MARGIN.3 - BUTTON_H) / 2.0)).abs() < 0.01,
                "distance from screen bottom on {w}x{h}: {from_bottom}"
            );
            let _ = bh;
        }
    }

    /// Content area (between status inset and strip) keeps working space on
    /// small screens.
    #[test]
    fn content_area_keeps_working_space() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            let content_h = s.strip_top - STATUS_HEIGHT - CONTENT_MARGIN.2 - CONTENT_MARGIN.3;
            assert!(
                content_h >= 60.0,
                "content height on {w}x{h}: {content_h}"
            );
        }
    }
}
