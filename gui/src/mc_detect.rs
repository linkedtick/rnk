//! Detects the installed Minecraft (Bedrock) package and its version
//! through the Android `PackageManager`, invoked directly from Rust over
//! JNI — no Kotlin/Java application code anywhere.

/// Package name of Minecraft Bedrock on Android.
pub const MINECRAFT_PACKAGE: &str = "com.mojang.minecraftpe";

/// Returns the installed Minecraft `versionName` (e.g. `"1.26.66"`), or
/// `None` when the package is not installed or we are not running on
/// Android. Detection is dynamic — never cached across process restarts
/// and re-checked whenever the Dashboard is shown.
pub fn minecraft_version() -> Option<String> {
    if !cfg!(target_os = "android") {
        return None; // desktop run — no Android context exists
    }
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let ctx_ptr = ctx.context();
    if vm_ptr.is_null() || ctx_ptr.is_null() {
        return None;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;

    // The registered context is the Activity (a Context).
    let activity = unsafe { jni::objects::JObject::from_raw(ctx_ptr as *mut jni::sys::_jobject) };

    let pkg = env.new_string(MINECRAFT_PACKAGE).ok()?;
    let pkg_obj: jni::objects::JObject = pkg.into();

    let pm = match env.call_method(
        &activity,
        "getPackageManager",
        "()Landroid/content/pm/PackageManager;",
        &[],
    ) {
        Ok(v) => v.l().ok()?,
        Err(_) => {
            env.exception_clear().ok();
            return None;
        }
    };

    // Throws NameNotFoundException when Minecraft is not installed.
    let info = match env.call_method(
        &pm,
        "getPackageInfo",
        "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
        &[jni::objects::JValue::Object(&pkg_obj)],
    ) {
        Ok(v) => v.l().ok()?,
        Err(_) => {
            env.exception_clear().ok();
            return None;
        }
    };

    let version = match env.get_field(&info, "versionName", "Ljava/lang/String;") {
        Ok(v) => v.l().ok()?,
        Err(_) => {
            env.exception_clear().ok();
            return None;
        }
    };
    if version.is_null() {
        return None;
    }
    let jstr = jni::objects::JString::from(version);
    let name = env.get_string(&jstr).ok()?.to_str().ok()?.to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_detection_reports_not_installed() {
        // On the host (no Android runtime) detection must honestly report
        // absence instead of inventing a version.
        assert!(minecraft_version().is_none());
    }

    #[test]
    fn package_name_is_the_real_one() {
        assert_eq!(MINECRAFT_PACKAGE, "com.mojang.minecraftpe");
    }
}
