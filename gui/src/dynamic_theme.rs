//! Material You dynamic colors (Android 12+).
//!
//! ProtoHax's theme calls Compose's `dynamicDarkColorScheme` /
//! `dynamicLightColorScheme`, which read the framework's public
//! `system_accent*` / `system_neutral*` color resources (the wallpaper
//! palette). This module fetches the same tones over JNI — no Kotlin, no
//! extra dependencies — so the app matches ProtoHax's on-device look.
//!
//! Desktop builds (and any lookup failure) return `None` and the caller
//! keeps the fixed nibiru/M3 palette.

use crate::theme::{self, Scheme};

/// Fetch the dynamic tone palette for `dark`, or `None` when unavailable
/// (pre-Android 12, resource lookup failure, desktop).
pub fn dynamic_scheme(dark: bool) -> Option<Scheme> {
    imp::fetch(dark)
}

#[cfg(target_os = "android")]
mod imp {
    use eframe::egui;
    use jni::objects::{JObject, JValue};
    use jni::JNIEnv;

    use super::*;

    /// Pending-Java-exception hygiene: clear it so the next JNI call is
    /// legal, then give up on this fetch (the caller falls back).
    fn abandon(env: &mut JNIEnv) {
        if matches!(env.exception_check(), Ok(true)) {
            env.exception_clear().ok();
        }
    }

    /// One `system_<family>_<tone>` color resource as an opaque RGB.
    fn tone(env: &mut JNIEnv, res: &JObject, family: &str, t: u8) -> Option<egui::Color32> {
        let name = env.new_string(format!("system_{family}_{t}")).ok()?;
        let kind = env.new_string("color").ok()?;
        let pkg = env.new_string("android").ok()?;
        let name_obj: JObject = name.into();
        let kind_obj: JObject = kind.into();
        let pkg_obj: JObject = pkg.into();
        let id = match env.call_method(
            res,
            "getIdentifier",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
            &[
                JValue::Object(&name_obj),
                JValue::Object(&kind_obj),
                JValue::Object(&pkg_obj),
            ],
        ) {
            Ok(v) => v.i().ok()?,
            Err(_) => {
                abandon(env);
                return None;
            }
        };
        if id == 0 {
            return None;
        }
        let theme = match env.call_method(res, "getTheme", "()Landroid/content/res/Theme;", &[]) {
            Ok(v) => v.l().ok()?,
            Err(_) => {
                abandon(env);
                return None;
            }
        };
        let argb = match env.call_method(
            res,
            "getColor",
            "(ILandroid/content/res/Theme;)I",
            &[JValue::Int(id), JValue::Object(&theme)],
        ) {
            Ok(v) => v.i().ok()? as u32,
            Err(_) => {
                abandon(env);
                return None;
            }
        };
        Some(egui::Color32::from_rgb(
            ((argb >> 16) & 0xff) as u8,
            ((argb >> 8) & 0xff) as u8,
            (argb & 0xff) as u8,
        ))
    }

    pub fn fetch(dark: bool) -> Option<Scheme> {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm();
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }.ok()?;
        let mut guard = vm.attach_current_thread().ok()?;
        let env: &mut JNIEnv = &mut guard;
        let ctx_ptr = ctx.context();
        let context = unsafe { JObject::from_raw(ctx_ptr as *mut jni::sys::_jobject) };

        let res = match env.call_method(
            &context,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        ) {
            Ok(v) => v.l().ok()?,
            Err(_) => {
                abandon(env);
                return None;
            }
        };

        let a1_10 = tone(env, &res, "accent1", 10)?;
        let a1_20 = tone(env, &res, "accent1", 20)?;
        let a1_30 = tone(env, &res, "accent1", 30)?;
        let a1_40 = tone(env, &res, "accent1", 40)?;
        let a1_80 = tone(env, &res, "accent1", 80)?;
        let a1_90 = tone(env, &res, "accent1", 90)?;
        let a1_100 = tone(env, &res, "accent1", 100)?;
        let a2_10 = tone(env, &res, "accent2", 10)?;
        let a2_30 = tone(env, &res, "accent2", 30)?;
        let a2_90 = tone(env, &res, "accent2", 90)?;
        let a3_10 = tone(env, &res, "accent3", 10)?;
        let a3_30 = tone(env, &res, "accent3", 30)?;
        let a3_90 = tone(env, &res, "accent3", 90)?;
        let n1_10 = tone(env, &res, "neutral1", 10)?;
        let n1_90 = tone(env, &res, "neutral1", 90)?;
        let n1_99 = tone(env, &res, "neutral1", 99)?;
        let n2_30 = tone(env, &res, "neutral2", 30)?;
        let n2_60 = tone(env, &res, "neutral2", 60)?;
        let n2_80 = tone(env, &res, "neutral2", 80)?;

        let lerp = theme::lerp_color;
        let fixed = if dark { theme::dark() } else { theme::light() };

        Some(if dark {
            // M3 dark mapping, identical to dynamicDarkColorScheme.
            Scheme {
                primary: a1_80,
                on_primary: a1_20,
                primary_container: a1_30,
                on_primary_container: a1_90,
                inverse_primary: a1_20,
                secondary_container: a2_30,
                on_secondary_container: a2_90,
                tertiary_container: a3_30,
                on_tertiary_container: a3_90,
                background: n1_10,
                on_background: n1_90,
                surface: n1_10,
                // surfaceContainer = tone17 ≈ blend(tone10, tone90, 7.5%).
                surface_container: lerp(n1_10, n1_90, 0.075),
                // surfaceContainerHigh ≈ tone22.
                surface_container_high: lerp(n1_10, n1_90, 0.13),
                on_surface: n1_90,
                on_surface_variant: n2_80,
                outline: n2_60,
                outline_variant: n2_30,
                error: fixed.error,
                on_error_container: fixed.on_error_container,
                error_container: fixed.error_container,
            }
        } else {
            // M3 light mapping, identical to dynamicLightColorScheme.
            Scheme {
                primary: a1_40,
                on_primary: a1_100,
                primary_container: a1_90,
                on_primary_container: a1_10,
                // Light inversePrimary is a pastel (it sits on dark
                // inverse surfaces and in ProtoHax's module rows).
                inverse_primary: a1_90,
                secondary_container: a2_90,
                on_secondary_container: a2_10,
                tertiary_container: a3_90,
                on_tertiary_container: a3_10,
                background: n1_99,
                on_background: n1_10,
                surface: n1_99,
                surface_container: lerp(n1_99, n1_10, 0.06),
                surface_container_high: lerp(n1_99, n1_10, 0.11),
                on_surface: n1_10,
                on_surface_variant: n2_30,
                outline: n2_60,
                outline_variant: n2_80,
                error: fixed.error,
                on_error_container: fixed.on_error_container,
                error_container: fixed.error_container,
            }
        })
    }
}

#[cfg(not(target_os = "android"))]
mod imp {
    pub fn fetch(_dark: bool) -> Option<crate::theme::Scheme> {
        None
    }
}
