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
        relay_engine::log_warn!("mc_detect", "ndk-context has null vm/context pointers");
        return None;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;

    // The registered context is an Activity/Application (a Context).
    let activity = unsafe { jni::objects::JObject::from_raw(ctx_ptr as *mut jni::sys::_jobject) };

    let pkg = env.new_string(MINECRAFT_PACKAGE).ok()?;
    let pkg_obj: jni::objects::JObject = pkg.into();

    let pm = match env.call_method(
        &activity,
        "getPackageManager",
        "()Landroid/content/pm/PackageManager;",
        &[],
    ) {
        Ok(v) => match v.l() {
            Ok(o) if !o.is_null() => o,
            _ => {
                relay_engine::log_warn!(
                    "mc_detect",
                    "{}",
                    describe(&mut env, "getPackageManager returned null")
                );
                return None;
            }
        },
        Err(e) => {
            relay_engine::log_warn!("mc_detect", "{} (jni: {e})", describe(&mut env, "getPackageManager"));
            return None;
        }
    };

    // Throws NameNotFoundException when Minecraft is not installed.
    // The (String, int) overload takes the package name AND the flags int —
    // jni-rs checks the argument count against the signature, so omitting
    // the flags argument made this call fail with InvalidArgList every time
    // (which read as "Minecraft is not installed").
    let info = match env.call_method(
        &pm,
        "getPackageInfo",
        "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
        &[
            jni::objects::JValue::Object(&pkg_obj),
            jni::objects::JValue::Int(0),
        ],
    ) {
        Ok(v) => match v.l() {
            Ok(o) if !o.is_null() => o,
            _ => {
                relay_engine::log_warn!(
                    "mc_detect",
                    "{}",
                    describe(&mut env, "getPackageInfo returned null")
                );
                return None;
            }
        },
        Err(e) => {
            relay_engine::log_warn!("mc_detect", "{} (jni: {e})", describe(&mut env, "getPackageInfo"));
            return None;
        }
    };

    let version = match env.get_field(&info, "versionName", "Ljava/lang/String;") {
        Ok(v) => v.l().ok()?,
        Err(_) => {
            relay_engine::log_warn!(
                "mc_detect",
                "{}",
                describe(&mut env, "PackageInfo.versionName")
            );
            return None;
        }
    };
    if version.is_null() {
        relay_engine::log_warn!("mc_detect", "PackageInfo.versionName is null");
        return None;
    }
    let jstr = jni::objects::JString::from(version);
    let name = env.get_string(&jstr).ok()?.to_str().ok()?.to_string();
    if name.is_empty() {
        relay_engine::log_warn!("mc_detect", "PackageInfo.versionName is empty");
        None
    } else {
        relay_engine::log_info!(
            "mc_detect",
            "Minecraft {} detected ({})",
            name,
            MINECRAFT_PACKAGE
        );
        Some(name)
    }
}

// ------------------------------------------------------------- launching

/// Runs `f` with a JNI env + the native Activity context (Android only).
fn with_activity<R>(
    f: impl FnOnce(&mut jni::JNIEnv, &jni::objects::JObject) -> Result<R, String>,
) -> Result<R, String> {
    if !cfg!(target_os = "android") {
        return Err("not running on Android".into());
    }
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let ctx_ptr = ctx.context();
    if vm_ptr.is_null() || ctx_ptr.is_null() {
        return Err("no Android context".into());
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }
        .map_err(|e| format!("JavaVM: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("attach: {e}"))?;
    let activity = unsafe { jni::objects::JObject::from_raw(ctx_ptr as *mut jni::sys::_jobject) };
    f(&mut env, &activity)
}

/// Best-effort message from a pending Java exception (cleared), so failures
/// like "Activity not found" reach the Logs screen instead of vanishing.
fn describe(env: &mut jni::JNIEnv, step: &str) -> String {
    let exc = if matches!(env.exception_check(), Ok(true)) {
        let e = env.exception_occurred().ok();
        env.exception_clear().ok();
        e
    } else {
        None
    };
    let text = exc
        .and_then(|exc| {
            env.call_method(&exc, "toString", "()Ljava/lang/String;", &[])
                .ok()
                .and_then(|v| v.l().ok())
        })
        .and_then(|obj| {
            let js = jni::objects::JString::from(obj);
            env.get_string(&js)
                .ok()
                .and_then(|s| s.to_str().ok().map(|t| t.to_string()))
        });
    match text {
        Some(t) => format!("{step}: {t}"),
        None => format!("{step} failed"),
    }
}

/// Starts Minecraft (Bedrock) with a plain launcher intent — the same
/// action as tapping its icon — so Connect can bring the game up ready to
/// join the relay's LAN entry.
pub fn launch_minecraft() -> Result<(), String> {
    with_activity(|env, activity| {
        // Canonical path: let PackageManager build the exact MAIN +
        // LAUNCHER intent with the component already resolved. This is
        // what launcher apps use and avoids any intent-resolution
        // ambiguity (the previous hand-built intent only produced a
        // silent log line when it failed).
        let intent = {
            let pm = env
                .call_method(
                    activity,
                    "getPackageManager",
                    "()Landroid/content/pm/PackageManager;",
                    &[],
                )
                .map_err(|_| describe(env, "getPackageManager"))?
                .l()
                .map_err(|e| format!("getPackageManager: {e}"))?;
            if pm.is_null() {
                return Err("PackageManager unavailable".into());
            }
            let pkg = env
                .new_string(MINECRAFT_PACKAGE)
                .map_err(|e| format!("string: {e}"))?;
            let pkg_obj: jni::objects::JObject = pkg.into();
            let launched = env.call_method(
                &pm,
                "getLaunchIntentForPackage",
                "(Ljava/lang/String;)Landroid/content/Intent;",
                &[jni::objects::JValue::Object(&pkg_obj)],
            );
            match launched {
                Ok(v) => {
                    let obj = v
                        .l()
                        .map_err(|e| format!("getLaunchIntentForPackage: {e}"))?;
                    if !obj.is_null() {
                        Some(obj)
                    } else {
                        None // not visible / no launcher activity
                    }
                }
                Err(e) => {
                    let msg = describe(env, "getLaunchIntentForPackage");
                    relay_engine::log_warn!("mc_detect", "{msg} (jni: {e})");
                    None
                }
            }
        };

        // Fallback: hand-built MAIN intent pinned to the package.
        let intent = match intent {
            Some(i) => i,
            None => {
                let intent_cls = env
                    .find_class("android/content/Intent")
                    .map_err(|_| describe(env, "find android.content.Intent"))?;
                let intent = env
                    .new_object(&intent_cls, "()V", &[])
                    .map_err(|_| describe(env, "new Intent"))?;
                let pkg = env
                    .new_string(MINECRAFT_PACKAGE)
                    .map_err(|e| format!("string: {e}"))?;
                let pkg_obj: jni::objects::JObject = pkg.into();
                env.call_method(
                    &intent,
                    "setPackage",
                    "(Ljava/lang/String;)Landroid/content/Intent;",
                    &[jni::objects::JValue::Object(&pkg_obj)],
                )
                .map_err(|_| describe(env, "Intent.setPackage"))?;
                let action = env
                    .new_string("android.intent.action.MAIN")
                    .map_err(|e| format!("string: {e}"))?;
                let action_obj: jni::objects::JObject = action.into();
                env.call_method(
                    &intent,
                    "setAction",
                    "(Ljava/lang/String;)Landroid/content/Intent;",
                    &[jni::objects::JValue::Object(&action_obj)],
                )
                .map_err(|_| describe(env, "Intent.setAction"))?;
                env.call_method(
                    &intent,
                    "addCategory",
                    "(Ljava/lang/String;)Landroid/content/Intent;",
                    &[jni::objects::JValue::Object(&{
                        let c = env
                            .new_string("android.intent.category.LAUNCHER")
                            .map_err(|e| format!("string: {e}"))?;
                        let c_obj: jni::objects::JObject = c.into();
                        c_obj
                    })],
                )
                .map_err(|_| describe(env, "Intent.addCategory"))?;
                intent
            }
        };

        // FLAG_ACTIVITY_NEW_TASK — required when starting from a
        // non-activity (Application) context; harmless from an Activity.
        env.call_method(
            &intent,
            "addFlags",
            "(I)Landroid/content/Intent;",
            &[jni::objects::JValue::Int(0x1000_0000)],
        )
        .map_err(|_| describe(env, "Intent.addFlags"))?;

        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[jni::objects::JValue::Object(&intent)],
        )
        .map_err(|_| describe(env, "startActivity"))?;
        relay_engine::log_info!("mc_detect", "Minecraft launch intent sent");
        Ok(())
    })
}

/// Opens a URL in the system browser (`Intent.ACTION_VIEW`) — used by the
/// About dialog's source-code link. Desktop builds return `Err`.
pub fn open_url(url: &str) -> Result<(), String> {
    with_activity(|env, activity| {
        let uri_cls = env
            .find_class("android/net/Uri")
            .map_err(|_| describe(env, "Uri class"))?;
        let uri = {
            let u = env
                .new_string(url)
                .map_err(|e| format!("string: {e}"))?;
            let u_obj: jni::objects::JObject = u.into();
            env.call_static_method(
                uri_cls,
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[jni::objects::JValue::Object(&u_obj)],
            )
            .map_err(|_| describe(env, "Uri.parse"))?
            .l()
            .map_err(|e| format!("Uri.parse: {e}"))?
        };
        let intent = {
            let cls = env
                .find_class("android/content/Intent")
                .map_err(|_| describe(env, "Intent class"))?;
            let action = {
                let a = env
                    .new_string("android.intent.action.VIEW")
                    .map_err(|e| format!("string: {e}"))?;
                let a_obj: jni::objects::JObject = a.into();
                a_obj
            };
            env.new_object(
                cls,
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[
                    jni::objects::JValue::Object(&action),
                    jni::objects::JValue::Object(&uri),
                ],
            )
            .map_err(|_| describe(env, "Intent.<init>"))?
        };
        // Required when starting from a non-activity context; harmless
        // from an Activity (same flag as launch_minecraft).
        env.call_method(
            &intent,
            "addFlags",
            "(I)Landroid/content/Intent;",
            &[jni::objects::JValue::Int(0x1000_0000)],
        )
        .map_err(|_| describe(env, "Intent.addFlags"))?;
        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[jni::objects::JValue::Object(&intent)],
        )
        .map_err(|_| describe(env, "startActivity"))?;
        Ok(())
    })
}

/// Opens Android's "Display over other apps" settings for this package so
/// the user can grant the overlay permission the floating button needs.
/// Desktop builds return `Err`.
pub fn open_overlay_settings() -> Result<(), String> {
    with_activity(|env, activity| {
        let uri_cls = env
            .find_class("android/net/Uri")
            .map_err(|_| describe(env, "Uri class"))?;
        let pkg = env
            .new_string("package:com.bedrockrelay.client")
            .map_err(|e| format!("string: {e}"))?;
        let pkg_obj: jni::objects::JObject = pkg.into();
        let uri = env
            .call_static_method(
                uri_cls,
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[jni::objects::JValue::Object(&pkg_obj)],
            )
            .map_err(|_| describe(env, "Uri.parse"))?
            .l()
            .map_err(|e| format!("Uri.parse: {e}"))?;
        let intent_cls = env
            .find_class("android/content/Intent")
            .map_err(|_| describe(env, "Intent class"))?;
        let action = env
            .new_string("android.settings.action.MANAGE_OVERLAY_PERMISSION")
            .map_err(|e| format!("string: {e}"))?;
        let action_obj: jni::objects::JObject = action.into();
        let intent = env
            .new_object(
                intent_cls,
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[
                    jni::objects::JValue::Object(&action_obj),
                    jni::objects::JValue::Object(&uri),
                ],
            )
            .map_err(|_| describe(env, "Intent.<init>"))?;
        env.call_method(
            &intent,
            "addFlags",
            "(I)Landroid/content/Intent;",
            &[jni::objects::JValue::Int(0x1000_0000)],
        )
        .map_err(|_| describe(env, "Intent.addFlags"))?;
        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[jni::objects::JValue::Object(&intent)],
        )
        .map_err(|_| describe(env, "startActivity"))?;
        Ok(())
    })
}

// ------------------------------------------------------- multicast lock

thread_local! {
    /// Held while the relay advertises on the LAN group (same thread as
    /// the engine op worker acquires/releases it on).
    static MULTICAST_LOCK: std::cell::RefCell<Option<jni::objects::GlobalRef>> =
        std::cell::RefCell::new(None);
}

/// Process-wide truth about the Wi-Fi multicast lock, readable from the
/// render thread — the Dashboard surfaces this because without the lock
/// Android silently drops the multicast pings Minecraft's LAN list needs.
static MULTICAST_LOCK_HELD: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether the Wi-Fi multicast lock is currently held.
pub fn multicast_lock_held() -> bool {
    MULTICAST_LOCK_HELD.load(std::sync::atomic::Ordering::Relaxed)
}

/// Why the last acquire attempt failed (`None` when held or never tried)
/// — the Dashboard shows this instead of a bare "unavailable".
static MULTICAST_LOCK_ERR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn multicast_lock_error() -> Option<String> {
    MULTICAST_LOCK_ERR
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

/// Acquires the Android Wi-Fi multicast lock — without it the driver drops
/// the multicast LAN pings Minecraft sends, and the relay's advertisement
/// (plus our own LAN scan) never sees them. Non-fatal when it fails.
pub fn acquire_multicast_lock() -> Result<(), String> {
    if MULTICAST_LOCK.with(|l| l.borrow().is_some()) {
        MULTICAST_LOCK_HELD.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut g) = MULTICAST_LOCK_ERR.lock() {
            *g = None;
        }
        return Ok(());
    }
    let out = with_activity(|env, activity| {
        let svc = env
            .new_string("wifi")
            .map_err(|e| format!("string: {e}"))?;
        let svc_obj: jni::objects::JObject = svc.into();
        let wifi = env
            .call_method(
                activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[jni::objects::JValue::Object(&svc_obj)],
            )
            .map_err(|_| describe(env, "getSystemService(wifi)"))?
            .l()
            .map_err(|_| "Wi-Fi service unavailable".to_string())?;
        if wifi.is_null() {
            return Err("Wi-Fi service unavailable".into());
        }
        let tag = env
            .new_string("rnk-lan")
            .map_err(|e| format!("string: {e}"))?;
        let tag_obj: jni::objects::JObject = tag.into();
        let lock = env
            .call_method(
                &wifi,
                "createMulticastLock",
                "(Ljava/lang/String;)Landroid/net/wifi/MulticastLock;",
                &[jni::objects::JValue::Object(&tag_obj)],
            )
            .map_err(|_| describe(env, "createMulticastLock"))?
            .l()
            .map_err(|_| "createMulticastLock returned null".to_string())?;
        env.call_method(&lock, "setReferenceCounted", "(Z)V", &[jni::objects::JValue::Bool(0)])
            .map_err(|_| describe(env, "MulticastLock.setReferenceCounted"))?;
        env.call_method(&lock, "acquire", "()V", &[])
            .map_err(|_| describe(env, "MulticastLock.acquire"))?;
        let global = env
            .new_global_ref(&lock)
            .map_err(|e| format!("global ref: {e}"))?;
        MULTICAST_LOCK.with(|l| *l.borrow_mut() = Some(global));
        MULTICAST_LOCK_HELD.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    });
    if let Ok(mut g) = MULTICAST_LOCK_ERR.lock() {
        *g = if out.is_err() {
            out.clone().err()
        } else {
            None
        };
    }
    out
}

// ------------------------------------------------------------- wake lock

thread_local! {
    /// Partial wake lock held while the relay runs, so the CPU keeps
    /// processing LAN pings while Minecraft is in the foreground and
    /// our app is backgrounded.
    static WAKE_LOCK: std::cell::RefCell<Option<jni::objects::GlobalRef>> =
        std::cell::RefCell::new(None);
}

/// Acquires a partial CPU wake lock for the relay session (non-fatal).
pub fn acquire_wake_lock() -> Result<(), String> {
    if WAKE_LOCK.with(|l| l.borrow().is_some()) {
        return Ok(());
    }
    with_activity(|env, activity| {
        let svc = env
            .new_string("power")
            .map_err(|e| format!("string: {e}"))?;
        let svc_obj: jni::objects::JObject = svc.into();
        let pm = env
            .call_method(
                activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[jni::objects::JValue::Object(&svc_obj)],
            )
            .map_err(|_| describe(env, "getSystemService(power)"))?
            .l()
            .map_err(|_| "PowerManager unavailable".to_string())?;
        if pm.is_null() {
            return Err("PowerManager unavailable".into());
        }
        let tag = env
            .new_string("BedrockRelay:relay")
            .map_err(|e| format!("string: {e}"))?;
        let tag_obj: jni::objects::JObject = tag.into();
        // PowerManager.PARTIAL_WAKE_LOCK = 0x1.
        let lock = env
            .call_method(
                &pm,
                "createWakeLock",
                "(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;",
                &[
                    jni::objects::JValue::Int(0x1),
                    jni::objects::JValue::Object(&tag_obj),
                ],
            )
            .map_err(|_| describe(env, "PowerManager.createWakeLock"))?
            .l()
            .map_err(|_| "createWakeLock returned null".to_string())?;
        if lock.is_null() {
            return Err("createWakeLock returned null".into());
        }
        env.call_method(&lock, "acquire", "()V", &[])
            .map_err(|_| describe(env, "WakeLock.acquire"))?;
        let global = env
            .new_global_ref(&lock)
            .map_err(|e| format!("global ref: {e}"))?;
        WAKE_LOCK.with(|l| *l.borrow_mut() = Some(global));
        relay_engine::log_info!("mc_detect", "partial wake lock held while relay runs");
        Ok(())
    })
}

/// Releases the wake lock (no-op when not held).
pub fn release_wake_lock() {
    let Some(lock) = WAKE_LOCK.with(|l| l.borrow_mut().take()) else {
        return;
    };
    let _ = with_activity(move |env, _activity| {
        env.call_method(&lock, "release", "()V", &[])
            .map_err(|_| describe(env, "WakeLock.release"))?;
        Ok(())
    });
}

/// Releases the multicast lock (no-op when not held).
pub fn release_multicast_lock() {
    MULTICAST_LOCK_HELD.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = MULTICAST_LOCK_ERR.lock() {
        *g = None;
    }
    let Some(lock) = MULTICAST_LOCK.with(|l| l.borrow_mut().take()) else {
        return;
    };
    let _ = with_activity(move |env, _activity| {
        env.call_method(&lock, "release", "()V", &[])
            .map_err(|_| describe(env, "MulticastLock.release"))?;
        Ok(()) // `lock` (global ref) drops right after the Java release.
    });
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

    #[test]
    fn desktop_launch_and_lock_report_honestly() {
        // No Android runtime on the host: both must fail cleanly instead of
        // pretending (the engine worker logs the failure and continues).
        assert!(launch_minecraft().is_err());
        assert!(acquire_multicast_lock().is_err());
        release_multicast_lock(); // no-op, must not panic
        assert!(acquire_wake_lock().is_err());
        release_wake_lock(); // no-op, must not panic
    }
}
