//! Android entry point. The whole app lives in the shared `reders` crate.

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("reders"));
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
    reders::platform::android::init(app.clone());

    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        vsync: true,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("Reders", options, Box::new(|cc| Ok(Box::new(reders::App::new(cc, vec![]))))) {
        log::error!("eframe: {e}");
    }
    // winit allows one event loop per process. If Android later re-creates the
    // activity in this process, android_main would run again and fail, so end
    // the process now (the library was saved when the app was dropped).
    std::process::exit(0);
}
