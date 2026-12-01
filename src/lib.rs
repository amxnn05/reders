//! Reders: a minimal black & white e-book library and reader.
//! Shared by the desktop binary (`src/main.rs`) and the Android app (`android/`).

pub mod app;
pub mod covers;
pub mod curl;
pub mod fonts;
pub mod glass;
pub mod formats;
pub mod icons;
pub mod model;
pub mod platform;
pub mod theme;
pub mod ui;
pub mod util;
pub mod widgets;
pub mod worker;

pub use app::App;
