//! Everything that differs between the desktop build and the Android build:
//! where data lives, how files are picked and opened, safe-area insets,
//! storage permission, and display refresh rate.

use std::path::{Path, PathBuf};

use eframe::egui;

/// True when the phone layout is used (Android only; the desktop UI is unchanged).
pub fn mobile() -> bool {
    cfg!(target_os = "android")
}

/// Whether files are picked with the built-in file browser instead of a system dialog.
pub fn in_app_picker() -> bool {
    mobile()
}

/// Where downloaded / exported files go when there is no save dialog.
pub fn export_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        PathBuf::from("/storage/emulated/0/Documents/Reders")
    }
    #[cfg(not(target_os = "android"))]
    {
        dirs::document_dir().unwrap_or_else(|| home_dir()).join("Reders")
    }
}

pub fn home_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        PathBuf::from("/storage/emulated/0")
    }
    #[cfg(not(target_os = "android"))]
    {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    }
}

/// Folders that usually hold books; shown as shortcuts in the file browser.
pub fn shortcut_dirs() -> Vec<(String, PathBuf)> {
    let home = home_dir();
    let mut v = vec![("Home".to_string(), home.clone())];
    for name in ["Books", "Download", "Downloads", "Documents"] {
        let p = home.join(name);
        if p.is_dir() {
            v.push((name.to_string(), p));
        }
    }
    v
}

pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        android::files_dir().join("data")
    }
    #[cfg(not(target_os = "android"))]
    {
        dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("reders")
    }
}

pub fn cache_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        android::files_dir().join("cache")
    }
    #[cfg(not(target_os = "android"))]
    {
        dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("reders")
    }
}

/// Show a file's folder in the system file manager. Returns false if unsupported.
pub fn reveal(path: &Path) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = path;
        false
    }
    #[cfg(not(target_os = "android"))]
    {
        let dir = path.parent().unwrap_or(path);
        std::process::Command::new("xdg-open").arg(dir).spawn().is_ok()
    }
}

/// Open a file with the system's default app. Returns false if unsupported.
pub fn open_external(path: &Path) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = path;
        false
    }
    #[cfg(not(target_os = "android"))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn().is_ok()
    }
}

/// Insets (in points) that UI must keep clear of: status bar, display cutout,
/// gesture / navigation bar. Zero on the desktop.
pub fn safe_area(ctx: &egui::Context) -> egui::Margin {
    #[cfg(target_os = "android")]
    {
        android::safe_area(ctx)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = ctx;
        egui::Margin::ZERO
    }
}

/// Can the app read the user's shared storage (Downloads, Books, …)?
pub fn has_storage_access() -> bool {
    #[cfg(target_os = "android")]
    {
        android::has_storage_access()
    }
    #[cfg(not(target_os = "android"))]
    {
        true
    }
}

/// Ask the system for access to shared storage (opens the settings page on Android 11+).
pub fn request_storage_access() {
    #[cfg(target_os = "android")]
    android::request_storage_access();
}

/// Send the app to the background (Back pressed on the library screen).
pub fn background() {
    #[cfg(target_os = "android")]
    android::move_to_back();
}

/// Hide the status bar while reading (immersive), restore it elsewhere.
pub fn set_immersive(on: bool) {
    #[cfg(target_os = "android")]
    android::set_immersive(on);
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

/// Dark status / navigation bar icons on a light app theme, light icons on dark.
pub fn set_light_bars(light: bool) {
    #[cfg(target_os = "android")]
    android::set_light_bars(light);
    #[cfg(not(target_os = "android"))]
    let _ = light;
}

/// Called every frame; cheap. Keeps the display at its highest refresh rate on Android.
pub fn frame_tick() {
    #[cfg(target_os = "android")]
    android::frame_tick();
}

#[cfg(target_os = "android")]
pub mod android {
    //! JNI / NDK glue. Every Java call runs on the native thread, so only
    //! thread-safe framework APIs are used here.

    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};

    use android_activity::AndroidApp;
    use eframe::egui;
    use jni::objects::{JObject, JValue};
    use jni::JavaVM;

    static APP: OnceLock<AndroidApp> = OnceLock::new();
    static FILES: OnceLock<PathBuf> = OnceLock::new();
    static IMMERSIVE: AtomicBool = AtomicBool::new(false);
    static LAST_WINDOW: AtomicUsize = AtomicUsize::new(0);
    static MAX_HZ: Mutex<Option<f32>> = Mutex::new(None);

    // Commands for the Java UI thread (window / system-bar calls must run there).
    const CMD_HIDE_STATUS: u8 = 1;
    const CMD_SHOW_STATUS: u8 = 2;
    const CMD_LIGHT_BARS: u8 = 3;
    const CMD_DARK_BARS: u8 = 4;
    const CMD_SETUP: u8 = 5;
    static UI_PIPE: OnceLock<i32> = OnceLock::new();

    pub fn init(app: AndroidApp) {
        let files = app
            .internal_data_path()
            .unwrap_or_else(|| PathBuf::from("/data/local/tmp/reders"));
        let _ = FILES.set(files);
        // A pipe watched by the UI thread's looper: writing a byte runs
        // `on_ui_thread` there. This is how NativeActivity (no Java code) can
        // safely touch the window from Rust.
        let mut fds = [0i32; 2];
        if unsafe { libc::pipe(fds.as_mut_ptr()) } == 0 {
            use std::os::fd::BorrowedFd;
            let read = fds[0];
            let ok = app
                .java_main_looper()
                .add_fd_with_callback(unsafe { BorrowedFd::borrow_raw(read) }, ndk::looper::FdEvent::INPUT, move |fd, _| {
                    use std::os::fd::AsRawFd;
                    let mut buf = [0u8; 16];
                    let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr() as *mut _, buf.len()) };
                    for &c in buf.iter().take(n.max(0) as usize) {
                        on_ui_thread(c);
                    }
                    true
                })
                .is_ok();
            if ok {
                let _ = UI_PIPE.set(fds[1]);
            }
        }
        let _ = APP.set(app);
        post(CMD_SETUP);
    }

    fn post(cmd: u8) {
        if let Some(&fd) = UI_PIPE.get() {
            unsafe {
                libc::write(fd, [cmd].as_ptr() as *const _, 1);
            }
        }
    }

    /// Runs on the Java UI thread.
    fn on_ui_thread(cmd: u8) {
        let sdk = sdk_int();
        let _ = with_env(|env, act| {
            let window = env.call_method(act, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
            if cmd == CMD_SETUP {
                // NativeActivity asks for a 16-bit window; use full colour (no banding).
                env.call_method(&window, "setFormat", "(I)V", &[JValue::Int(1)])?; // PixelFormat.RGBA_8888
                if sdk >= 30 {
                    // Always draw edge to edge, so hiding the status bar never resizes
                    // the window (which would stretch frames / reflow the page).
                    env.call_method(&window, "setDecorFitsSystemWindows", "(Z)V", &[JValue::Bool(0)])?;
                    env.call_method(&window, "setStatusBarColor", "(I)V", &[JValue::Int(0)])?;
                    env.call_method(&window, "setNavigationBarColor", "(I)V", &[JValue::Int(0)])?;
                    env.call_method(&window, "setNavigationBarContrastEnforced", "(Z)V", &[JValue::Bool(0)])?;
                }
                return Ok(());
            }
            if sdk >= 30 {
                let ctl = env.call_method(&window, "getInsetsController", "()Landroid/view/WindowInsetsController;", &[])?.l()?;
                if ctl.is_null() {
                    return Ok(());
                }
                let status = env.call_static_method("android/view/WindowInsets$Type", "statusBars", "()I", &[])?.i()?;
                match cmd {
                    CMD_HIDE_STATUS => {
                        // BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE: a swipe peeks the bar.
                        env.call_method(&ctl, "setSystemBarsBehavior", "(I)V", &[JValue::Int(2)])?;
                        env.call_method(&ctl, "hide", "(I)V", &[JValue::Int(status)])?;
                    }
                    CMD_SHOW_STATUS => {
                        env.call_method(&ctl, "show", "(I)V", &[JValue::Int(status)])?;
                    }
                    CMD_LIGHT_BARS | CMD_DARK_BARS => {
                        // APPEARANCE_LIGHT_STATUS_BARS = 8, APPEARANCE_LIGHT_NAVIGATION_BARS = 16
                        let mask = 8 | 16;
                        let v = if cmd == CMD_LIGHT_BARS { mask } else { 0 };
                        env.call_method(&ctl, "setSystemBarsAppearance", "(II)V", &[JValue::Int(v), JValue::Int(mask)])?;
                    }
                    _ => {}
                }
            } else {
                // API 26-29: system UI visibility flags on the decor view.
                static FLAGS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
                const FULLSCREEN: i32 = 0x4 | 0x1000; // FULLSCREEN | IMMERSIVE_STICKY
                const LIGHT: i32 = 0x2000 | 0x10; // LIGHT_STATUS_BAR | LIGHT_NAVIGATION_BAR
                let f = FLAGS.load(Ordering::Relaxed);
                let f = match cmd {
                    CMD_HIDE_STATUS => f | FULLSCREEN,
                    CMD_SHOW_STATUS => f & !FULLSCREEN,
                    CMD_LIGHT_BARS => f | LIGHT,
                    CMD_DARK_BARS => f & !LIGHT,
                    _ => f,
                };
                FLAGS.store(f, Ordering::Relaxed);
                let decor = env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?.l()?;
                env.call_method(&decor, "setSystemUiVisibility", "(I)V", &[JValue::Int(f)])?;
            }
            Ok(())
        });
    }

    pub fn app() -> Option<&'static AndroidApp> {
        APP.get()
    }

    pub fn files_dir() -> PathBuf {
        FILES.get().cloned().unwrap_or_else(|| PathBuf::from("/data/local/tmp/reders"))
    }

    fn with_env<R>(f: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<R>) -> Option<R> {
        let app = APP.get()?;
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut _) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let r = f(&mut env, &activity);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            return None;
        }
        r.ok()
    }

    fn sdk_int() -> i32 {
        static SDK: OnceLock<i32> = OnceLock::new();
        *SDK.get_or_init(|| with_env(|env, _| env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()).unwrap_or(26))
    }

    static INSETS: Mutex<Option<([i32; 4], std::time::Instant)>> = Mutex::new(None);

    /// System bar + cutout insets in pixels (left, top, right, bottom), ignoring
    /// whether the bars are currently shown, so the layout never jumps.
    fn stable_insets() -> Option<[i32; 4]> {
        {
            let g = INSETS.lock().unwrap();
            if let Some((v, at)) = *g {
                if at.elapsed().as_secs_f32() < 0.5 {
                    return Some(v);
                }
            }
        }
        let v = with_env(|env, act| {
            let window = env.call_method(act, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
            let decor = env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?.l()?;
            let wi = env.call_method(&decor, "getRootWindowInsets", "()Landroid/view/WindowInsets;", &[])?.l()?;
            if wi.is_null() {
                return Ok(None);
            }
            let t = |env: &mut jni::JNIEnv, name: &str| env.call_static_method("android/view/WindowInsets$Type", name, "()I", &[]).and_then(|v| v.i());
            let mask = t(env, "statusBars")? | t(env, "navigationBars")? | t(env, "displayCutout")?;
            let ins = env.call_method(&wi, "getInsetsIgnoringVisibility", "(I)Landroid/graphics/Insets;", &[JValue::Int(mask)])?.l()?;
            let f = |env: &mut jni::JNIEnv, n: &str| env.get_field(&ins, n, "I").and_then(|v| v.i());
            Ok(Some([f(env, "left")?, f(env, "top")?, f(env, "right")?, f(env, "bottom")?]))
        })
        .flatten()?;
        *INSETS.lock().unwrap() = Some((v, std::time::Instant::now()));
        Some(v)
    }

    /// Safe-area insets in points. API 30+: stable system-bar insets (the window
    /// is edge to edge). Older: from the content rect.
    pub fn safe_area(ctx: &egui::Context) -> egui::Margin {
        let ppp = ctx.pixels_per_point().max(0.5);
        let px = |v: i32| ((v.max(0) as f32) / ppp).round().min(120.0) as i8;
        if sdk_int() >= 30 {
            if let Some([l, t, r, b]) = stable_insets() {
                return egui::Margin { left: px(l), right: px(r), top: px(t), bottom: px(b) };
            }
        }
        let Some(app) = APP.get() else { return egui::Margin::ZERO };
        let r = app.content_rect();
        if r.right <= r.left || r.bottom <= r.top {
            return egui::Margin::ZERO;
        }
        let screen = ctx.screen_rect();
        let (w, h) = ((screen.width() * ppp).round() as i32, (screen.height() * ppp).round() as i32);
        egui::Margin { left: px(r.left), right: px(w - r.right), top: px(r.top), bottom: px(h - r.bottom) }
    }

    pub fn has_storage_access() -> bool {
        if sdk_int() >= 30 {
            with_env(|env, _| env.call_static_method("android/os/Environment", "isExternalStorageManager", "()Z", &[])?.z())
                .unwrap_or(false)
        } else {
            with_env(|env, act| {
                let perm = env.new_string("android.permission.READ_EXTERNAL_STORAGE")?;
                let r = env
                    .call_method(act, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&perm)])?
                    .i()?;
                Ok(r == 0)
            })
            .unwrap_or(false)
        }
    }

    pub fn request_storage_access() {
        if sdk_int() >= 30 {
            let ok = with_env(|env, act| {
                let pkg: JObject = env.call_method(act, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
                let pkg = env.get_string((&pkg).into())?.to_str().unwrap_or("").to_string();
                let uri_s = env.new_string(format!("package:{pkg}"))?;
                let uri = env
                    .call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[JValue::Object(&uri_s)])?
                    .l()?;
                let action = env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")?;
                let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;Landroid/net/Uri;)V", &[JValue::Object(&action), JValue::Object(&uri)])?;
                env.call_method(act, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
                Ok(())
            });
            if ok.is_none() {
                // Some devices lack the per-app page; open the general list instead.
                let _ = with_env(|env, act| {
                    let action = env.new_string("android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION")?;
                    let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
                    env.call_method(act, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
                    Ok(())
                });
            }
        } else {
            let _ = with_env(|env, act| {
                let arr = env.new_object_array(1, "java/lang/String", JObject::null())?;
                let perm = env.new_string("android.permission.READ_EXTERNAL_STORAGE")?;
                env.set_object_array_element(&arr, 0, perm)?;
                env.call_method(act, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&arr), JValue::Int(7)])?;
                Ok(())
            });
        }
    }

    pub fn move_to_back() {
        let _ = with_env(|env, act| env.call_method(act, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)])?.z());
    }

    /// Hide the status bar for full-screen reading (done on the UI thread).
    pub fn set_immersive(on: bool) {
        if IMMERSIVE.swap(on, Ordering::Relaxed) != on {
            post(if on { CMD_HIDE_STATUS } else { CMD_SHOW_STATUS });
        }
    }

    static LIGHT_BARS: Mutex<Option<bool>> = Mutex::new(None);

    /// Dark system-bar icons on a light theme and vice versa (on the UI thread).
    pub fn set_light_bars(light: bool) {
        let mut g = LIGHT_BARS.lock().unwrap();
        if *g != Some(light) {
            *g = Some(light);
            post(if light { CMD_LIGHT_BARS } else { CMD_DARK_BARS });
        }
    }

    /// Highest refresh rate the display supports (e.g. 120 on a 120 Hz phone).
    fn max_refresh() -> f32 {
        let mut g = MAX_HZ.lock().unwrap();
        if let Some(v) = *g {
            return v;
        }
        let v = with_env(|env, act| {
            let wm = env.call_method(act, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
            let disp = env.call_method(&wm, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()?;
            let modes = env.call_method(&disp, "getSupportedModes", "()[Landroid/view/Display$Mode;", &[])?.l()?;
            let arr: jni::objects::JObjectArray = modes.into();
            let n = env.get_array_length(&arr)?;
            let mut best = 60.0f32;
            for i in 0..n {
                let m = env.get_object_array_element(&arr, i)?;
                let hz = env.call_method(&m, "getRefreshRate", "()F", &[])?.f()?;
                best = best.max(hz);
            }
            Ok(best)
        })
        .unwrap_or(60.0);
        *g = Some(v);
        v
    }

    type SetFrameRate = unsafe extern "C" fn(*mut std::ffi::c_void, f32, i8) -> i32;

    /// Ask the compositor to run this surface at the display's top refresh rate.
    /// Uses ANativeWindow_setFrameRate (API 30+), looked up at runtime so older
    /// Android versions still load the library.
    pub fn frame_tick() {
        // Only look at the window occasionally (see `safe_area` for why).
        static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
        {
            let mut l = LAST.lock().unwrap();
            if l.map(|t| t.elapsed().as_secs_f32() < 2.0).unwrap_or(false) {
                return;
            }
            *l = Some(std::time::Instant::now());
        }
        let Some(app) = APP.get() else { return };
        let Some(win) = app.native_window() else {
            LAST_WINDOW.store(0, Ordering::Relaxed);
            return;
        };
        let ptr = win.ptr().as_ptr() as usize;
        if LAST_WINDOW.swap(ptr, Ordering::Relaxed) == ptr {
            return;
        }
        let hz = max_refresh();
        unsafe {
            let sym = libc::dlsym(libc::RTLD_DEFAULT, c"ANativeWindow_setFrameRate".as_ptr());
            if !sym.is_null() {
                let f: SetFrameRate = std::mem::transmute(sym);
                f(ptr as *mut _, hz, 0);
            }
        }
    }
}
