mod app;
mod indicator;
mod terminal;
mod text_input;
mod theme;
mod ui;
mod views;

use app::ClanmanApp;
use gpui_kit::assets::AllAssets;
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

    // Full Lucide catalog so views can use any icon by name.
    gpui_kit::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let rt_clone = rt.clone();
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1440.0), px(900.0)),
                        cx,
                    ))),
                    window_min_size: Some(size(px(1040.0), px(640.0))),
                    // macOS: let the sidebar run under a transparent title bar. Linux
                    // window managers keep their own decorations.
                    titlebar: Some(TitlebarOptions {
                        title: Some("Clanman".into()),
                        appears_transparent: cfg!(target_os = "macos"),
                        traffic_light_position: Some(point(px(14.0), px(15.0))),
                    }),
                    ..WindowOptions::default()
                },
                cx,
                move |window, cx| cx.new(|cx| ClanmanApp::new(rt_clone, window, cx)),
            )
            .expect("failed to open Clanman desktop window");
        });
}
