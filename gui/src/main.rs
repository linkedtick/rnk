//! Desktop entry point (development/testing). Android uses `android_main`
//! in `lib.rs`, which NativeActivity resolves inside libgui.so.

fn main() {
    if let Err(err) = gui::run_desktop() {
        eprintln!("eframe error: {err}");
    }
}
