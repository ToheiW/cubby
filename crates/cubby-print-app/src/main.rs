use cubby_print_app::{
    bind_keys, deliver_open_paths, parse_cli_paths, OpenUrlQueue, PrintBatchApp,
};
use gpui_kit::{
    px, size, AnyWindowHandle, App, AppContext as _, Bounds, Entity, TitlebarOptions, WeakEntity,
    WindowBounds, WindowOptions,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

type ActiveWindowRef = (AnyWindowHandle, WeakEntity<PrintBatchApp>);

fn open_batch_window(
    initial_paths: Vec<PathBuf>,
    cx: &mut App,
) -> (AnyWindowHandle, Entity<PrintBatchApp>) {
    let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(860.), px(560.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Cubby Print".into()),
            ..Default::default()
        }),
        ..WindowOptions::default()
    };

    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| PrintBatchApp::new(initial_paths, window, cx))
    })
    .expect("failed to open Cubby Print window")
}

fn main() {
    let cli_paths = parse_cli_paths(std::env::args_os().skip(1));
    let url_queue = OpenUrlQueue::new();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);

    let queue_for_urls = url_queue.clone();
    app.on_open_urls(move |urls| {
        queue_for_urls.push_urls(&urls);
    });

    let active_window: Rc<RefCell<Option<ActiveWindowRef>>> = Rc::new(RefCell::new(None));

    let window_for_reopen = active_window.clone();
    app.on_reopen(move |cx| {
        let existing = window_for_reopen.borrow().clone();
        let existing_alive = existing.is_some_and(|(handle, weak_view)| {
            weak_view.upgrade().is_some()
                && handle
                    .update(cx, |_, window, _| {
                        window.activate_window();
                    })
                    .is_ok()
        });
        if !existing_alive {
            let (handle, view) = open_batch_window(Vec::new(), cx);
            *window_for_reopen.borrow_mut() = Some((handle, view.downgrade()));
        }
        cx.activate(true);
    });

    app.run(move |cx| {
        gpui_kit::init(cx);
        bind_keys(cx);

        let mut initial_paths = cli_paths;
        initial_paths.extend(url_queue.drain_now());

        let (handle, view) = open_batch_window(initial_paths, cx);
        *active_window.borrow_mut() = Some((handle, view.downgrade()));
        cx.activate(true);

        let queue_for_loop = url_queue.clone();
        let window_for_loop = active_window.clone();
        cx.spawn(async move |cx| loop {
            let paths = queue_for_loop.next_batch().await;
            cx.update(|cx| {
                deliver_open_paths(&window_for_loop, paths, cx, open_batch_window);
            });
        })
        .detach();
    });
}
