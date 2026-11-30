mod app;
mod terminal;
mod text_input;
mod theme;
mod views;

use app::ClanmanApp;
use gpui_kit::*;
use std::sync::Arc;

fn main() {
    tracing_subscriber::fmt::init();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime"),
    );

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let rt_clone = rt.clone();
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.0), px(900.0)),
                    cx,
                ))),
                ..WindowOptions::default()
            },
            cx,
            move |window, cx| cx.new(|cx| ClanmanApp::new(rt_clone, window, cx)),
        )
        .expect("failed to open Clanman desktop window");
    });
}
