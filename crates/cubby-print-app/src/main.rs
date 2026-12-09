use cubby_print_app::PrintBatchApp;
use gpui_kit::{px, size, AppContext as _, Bounds, WindowBounds, WindowOptions};
use std::path::PathBuf;

fn main() {
    let initial_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..WindowOptions::default()
            };

            let paths = initial_paths.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new(paths, window, cx))
            })
            .expect("failed to open Cubby Batch Printer window");
        });
}
