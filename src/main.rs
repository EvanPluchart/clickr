// Pas de console qui s'ouvre derrière la fenêtre en version release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod config;
mod engine;
mod system;
mod ui;

use config::Config;
use engine::Engine;
use gpui::{
    App, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use system::Hotkey;
use ui::ClickrView;

fn main() {
    let config = Config::load();
    let (events_tx, events_rx) = flume::unbounded();
    let engine = Engine::new(config.clone(), events_tx);
    let hotkey = Hotkey::spawn(engine.clone(), config.hotkey_vk);

    gpui_platform::application()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(400.), px(740.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Clickr".into()),
                        appears_transparent: true,
                        traffic_light_position: None,
                    }),
                    is_resizable: true,
                    window_min_size: Some(size(px(360.), px(420.))),
                    window_background: WindowBackgroundAppearance::Opaque,
                    app_id: Some("clickr".into()),
                    ..Default::default()
                },
                |_window, cx| cx.new(|cx| ClickrView::new(config, engine, hotkey, events_rx, cx)),
            )
            .detach_and_log_err(cx);

            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
}
