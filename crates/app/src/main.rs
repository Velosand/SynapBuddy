#![cfg_attr(target_family = "wasm", no_main)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod blocks;
mod design;
mod editor;
mod storage;
mod workspace;

use gpui::{App, Application, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use std::borrow::Cow;
use workspace::Workspace;

#[cfg(not(target_family = "wasm"))]
fn main() {
    start(gpui_platform::application());
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn web_main() {
    gpui_platform::web_init();
    start(gpui_platform::single_threaded_web());
}

fn start(app: Application) {
    app.run(|cx: &mut App| {
        let fonts = [
            include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBold.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/IBMPlexSans-Italic.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBoldItalic.ttf").as_slice(),
        ];
        cx.text_system()
            .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
            .expect("bundled fonts");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        design::install(
            cx,
            &Default::default(),
            cx.window_appearance(),
            design::EXAMPLE,
        )
        .expect("bundled design");
        let bounds = Bounds::centered(None, size(px(1160.), px(780.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(420.), px(300.))),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("SynapBuddy");
                cx.activate(true);
                cx.new(|cx| Workspace::new(window, cx))
            },
        )
        .detach_and_log_err(cx);
    });
}
