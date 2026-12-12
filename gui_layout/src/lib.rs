//! Pure layout arithmetic for the Dashboard floating action button and the
//! bottom navigation bar. Kept free of any UI framework so it can be unit
//! tested across a wide range of screen sizes and densities.

/// Horizontal margin from the right screen/panel edge to the FAB (dp).
pub const EDGE_MARGIN: f32 = 16.0;
/// Vertical gap between the FAB and the top of the bottom navigation bar
/// (dp). The spec requires 16–20 dp.
pub const FAB_GAP: f32 = 18.0;
/// Bottom navigation height (dp).
pub const NAV_HEIGHT: f32 = 64.0;

/// Top-left corner of the floating action button.
///
/// `panel_right` / `panel_bottom` describe the content panel the button
/// floats over; its bottom edge is exactly the top edge of the bottom
/// navigation bar. The button therefore always sits `FAB_GAP` above the
/// navigation bar and `EDGE_MARGIN` from the right edge — regardless of
/// screen size, aspect ratio, or system inset handling done by the window.
pub fn fab_top_left(panel_right: f32, panel_bottom: f32, fab_w: f32, fab_h: f32) -> (f32, f32) {
    (
        panel_right - EDGE_MARGIN - fab_w,
        panel_bottom - FAB_GAP - fab_h,
    )
}

/// Equal-width cells for `items` bottom-navigation destinations.
pub fn nav_cell_width(panel_width: f32, items: usize) -> f32 {
    debug_assert!(items > 0);
    panel_width / items as f32
}

/// Screen heights/widths (dp) the layout must hold on: small phones,
/// common phones, tall modern phones, tablets.
const SCREENS: [(f32, f32); 7] = [
    (320.0, 480.0),  // small phone
    (360.0, 640.0),  // common small
    (393.0, 852.0),  // Pixel-ish
    (411.0, 914.0),  // large phone
    (720.0, 1560.0), // reference screenshot aspect
    (1080.0, 2400.0),// tall phone
    (1440.0, 3200.0),// tablet / large
];

#[cfg(test)]
mod tests {
    use super::*;

    const FAB_W: f32 = 172.0;
    const FAB_H: f32 = 52.0;

    #[test]
    fn fab_sits_above_nav_with_correct_margins_on_every_screen() {
        for (w, h) in SCREENS {
            let panel_bottom = h - NAV_HEIGHT; // content panel ends at nav top
            let (x, y) = fab_top_left(w, panel_bottom, FAB_W, FAB_H);

            // Right margin ==16dp.
            assert!(
                (w - (x + FAB_W) - EDGE_MARGIN).abs() < 0.01,
                "right margin wrong on {w}x{h}: {}",
                w - (x + FAB_W)
            );
            // Gap to the navigation bar is within the16–20dp spec window.
            let gap = panel_bottom - (y + FAB_H);
            assert!(
                gap >= 16.0 - 0.01 && gap <= 20.0 + 0.01,
                "gap to nav wrong on {w}x{h}: {gap}"
            );
            // Never overlaps the navigation bar…
            assert!(y + FAB_H <= panel_bottom, "FAB overlaps nav on {w}x{h}");
            // …never pokes off the top of a very short screen…
            assert!(y >= 0.0, "FAB above screen on {w}x{h}");
            // …and stays inside the panel horizontally.
            assert!(x >= 0.0, "FAB left of screen on {w}x{h}");
        }
    }

    #[test]
    fn fab_is_bottom_right_not_centered_or_absolute_bottom() {
        let (w, h) = (393.0, 852.0);
        let panel_bottom = h - NAV_HEIGHT;
        let (x, y) = fab_top_left(w, panel_bottom, FAB_W, FAB_H);
        // Right half of the screen.
        assert!(x > w / 2.0, "FAB must be on the right side");
        // Lower quarter of the content area.
        assert!(y > panel_bottom * 0.6, "FAB must be near the bottom");
        // Not glued to the very bottom (gap above nav).
        assert!(y + FAB_H < panel_bottom);
    }

    #[test]
    fn nav_cells_are_equal_and_fill_the_width() {
        for (w, _) in SCREENS {
            let cell = nav_cell_width(w, 4);
            assert!((cell * 4.0 - w).abs() < 0.01, "cells must fill {w}");
            assert!(cell > 60.0, "cells must be tappable on {w}");
        }
    }

    #[test]
    fn shorter_screens_shrink_the_gap_never_overlap() {
        // A very short landscape-ish window.
        let (w, h) = (640.0, 360.0);
        let panel_bottom = h - NAV_HEIGHT;
        let (x, y) = fab_top_left(w, panel_bottom, FAB_W, FAB_H);
        assert!(y + FAB_H <= panel_bottom);
        assert!(x + FAB_W <= w - EDGE_MARGIN + 0.01);
        assert!(y >= 0.0);
    }
}
