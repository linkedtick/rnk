//! Layout-contract math for the main-menu bottom stack — the ProtoHax
//! (Material3) shell:
//!
//! ```text
//! screen top  ── status inset (overlay,26px)
//!              ── content (central panel) with the floating
//!                 Extended FAB ("Connect"/"Disconnect") at bottom-end
//! nav top     ── Material3 navigation bar80px:
//!                 [ Dashboard | Configs | Accounts | Settings ]
//!                 selected item =64×32 pill + icon + label; others icon only
//! screen end  ──
//! ```

/// Material3 `NavigationBar` height.
pub const NAV_HEIGHT: f32 = 80.0;
/// Bottom navigation inner margins — M3 bars run full-bleed.
pub const NAV_MARGIN: (f32, f32, f32, f32) = (0.0, 0.0, 0.0, 0.0);
/// M3 active-indicator pill (64×32, fully rounded).
pub const PILL_W: f32 = 64.0;
pub const PILL_H: f32 = 32.0;
/// Extended FAB:56dp tall, minimum width for icon+label ("Connect").
pub const FAB_H: f32 = 56.0;
pub const FAB_MIN_W: f32 = 150.0;
/// FAB margins from the navigation bar and the screen edge (M316dp).
pub const FAB_MARGIN: f32 = 16.0;
/// Central panel inner margins (left, right, top, bottom).
pub const CONTENT_MARGIN: (f32, f32, f32, f32) = (18.0, 18.0, 16.0, 4.0);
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
    /// Top edge of the central content area (= top of the nav bar).
    pub content_bottom: f32,
    pub nav_top: f32,
    /// Extended FAB rect `(x, y, w, h)` floating above the nav, bottom-right.
    pub fab: (f32, f32, f32, f32),
    /// Equal width of each of the four nav cells.
    pub nav_cell_w: f32,
}

/// Compute the bottom stack for a screen size. Mirrors how egui partitions
/// the screen: navigation flush to the bottom, content above it, and the
/// Connect FAB floating16dp above the bar at the right edge.
pub fn bottom_stack(screen_w: f32, screen_h: f32) -> BottomStack {
    let nav_top = screen_h - NAV_HEIGHT;

    let fab_w = FAB_MIN_W;
    let fab_x = screen_w - FAB_MARGIN - fab_w;
    let fab_y = nav_top - FAB_MARGIN - FAB_H;
    let fab = (fab_x, fab_y, fab_w, FAB_H);

    // Nav: full-bleed, four equal cells split the width (minus spacing).
    let cell_w = (screen_w - NAV_MARGIN.0 - NAV_MARGIN.1 - 3.0 * ITEM_SPACING) / 4.0;

    BottomStack {
        screen_w,
        screen_h,
        content_bottom: nav_top,
        nav_top,
        fab,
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

    /// Content sits directly above the nav bar; the nav fits; the FAB is
    /// fully on screen, right-aligned, and never overlaps the bar.
    #[test]
    fn stack_is_ordered_and_in_bounds_on_all_sizes() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            assert!(s.content_bottom > 0.0, "content bottom on {w}x{h}");
            assert_eq!(s.content_bottom, s.nav_top);
            assert!(s.nav_top >= NAV_HEIGHT, "nav fits on {w}x{h}");
            // The whole bottom stack leaves room for the cards above it.
            assert!(
                s.nav_top >= 120.0,
                "content area too small on {w}x{h}: {}",
                s.nav_top
            );

            let (fx, fy, fw, fh) = s.fab;
            assert!(fw >= FAB_MIN_W && fh == FAB_H, "fab size");
            // Fully on screen.
            assert!(fx >= 0.0, "fab left edge on {w}x{h}");
            assert!(fy >= STATUS_HEIGHT, "fab top edge on {w}x{h}");
            // Reference spacing: right margin and gap above the navigation.
            let right_margin = w - (fx + fw);
            assert!(
                (right_margin - FAB_MARGIN).abs() < 0.01,
                "fab right margin on {w}x{h}: {right_margin}"
            );
            let gap = s.nav_top - (fy + fh);
            assert!(
                (gap - FAB_MARGIN).abs() < 0.01,
                "fab gap above nav on {w}x{h}: {gap}"
            );
            // Never overlapping the navigation.
            assert!(fy + fh < s.nav_top, "fab above nav on {w}x{h}");
        }
    }

    /// Four nav cells are equal, fill the full bar width (minus spacing)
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

    /// The Connect FAB sits at the bottom-right — right of centre, exactly
    /// one FAB height + margin above the screen bottom (i.e. clear of the
    /// navigation bar).
    #[test]
    fn connect_fab_is_bottom_right_above_nav() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            let (fx, fy, fw, fh) = s.fab;
            assert!(fx + fw > w * 0.5, "fab on the right on {w}x{h}");
            let from_bottom = h - (fy + fh);
            assert!(
                (from_bottom - (NAV_HEIGHT + FAB_MARGIN)).abs() < 0.01,
                "distance from screen bottom on {w}x{h}: {from_bottom}"
            );
            assert!(fy + fh < s.nav_top, "fab clears the nav on {w}x{h}");
        }
    }

    /// Content area (between status inset and nav) keeps working space on
    /// small screens.
    #[test]
    fn content_area_keeps_working_space() {
        for (w, h) in SIZES {
            let s = bottom_stack(w, h);
            let content_h = s.nav_top - STATUS_HEIGHT - CONTENT_MARGIN.2 - CONTENT_MARGIN.3;
            assert!(
                content_h >= 60.0,
                "content height on {w}x{h}: {content_h}"
            );
        }
    }
}
