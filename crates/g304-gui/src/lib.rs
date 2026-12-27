//! G304 configurator GUI — gpui-kit 0.13 (gpui-pre 0.3.16 underneath).
//!
//! All HID++ I/O runs on the `g304-hid` worker thread (see `device.rs`); the
//! UI thread only renders snapshots and sends commands.
//!
//! The window is opened by [`run_gui`]. The standalone `g304gui.exe` and the
//! merged `G304mouse.exe` both call it.

pub mod app;
pub mod device;
pub mod views;

use gpui_kit::*;

/// Window title, also shown in the taskbar.
pub const WINDOW_TITLE: &str = "G304 鼠标配置器";

/// Open the configurator window and run the event loop until it closes.
pub fn run_gui() {
    application()
        .with_assets(assets::Assets)
        .run(|cx| {
            init(cx);
            let bounds = Bounds::centered(None, size(px(980.), px(680.)), cx);
            open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(880.), px(560.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some(WINDOW_TITLE.into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    window.set_rem_size(px(20.));
                    cx.new(|cx| app::App::new(cx))
                },
            )
            .detach_and_log_err(cx);
        });
}
