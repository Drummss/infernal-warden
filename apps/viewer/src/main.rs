//! The Infernal Supervisor viewer: a window onto the history the collector records.
//!
//! It reads the shared history unless its first argument names another database.

// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alerts;
mod app;
mod assets;
mod components;
mod firewall;
mod format;
mod history;
mod identity;
mod live;
mod places;
mod setup;
mod theme;
#[cfg(test)]
mod ui_test;

use std::sync::Arc;

use gpui_kit::{
    App, AppContext, Bounds, TaskExt, WindowBounds, WindowOptions, component::TitleBar, px, size,
};

use crate::{app::Viewer, assets::AppAssets, history::Local};

fn main() {
    let database: Option<std::path::PathBuf> = std::env::args_os().nth(1).map(Into::into);
    // Without a folder for them, the window does without the databases of places.
    let places = infernal_places::default_folder().ok();
    let mut history = Local::new(database.clone());
    if let Some(folder) = &places {
        history = history.placing(folder.clone());
    }
    let history = Arc::new(history);
    let setup = Arc::new(setup::Local::new(database));
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            theme::apply(cx);
            let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Narrower than this, the table's fixed columns leave no room for a destination's name.
                window_min_size: Some(size(px(1040.), px(560.))),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| {
                    Viewer::new(
                        history,
                        setup,
                        std::rc::Rc::new(live::Local::new()),
                        window,
                        cx,
                    )
                    .alerting(std::rc::Rc::new(alerts::Local))
                    .identifying(Arc::new(identity::Local))
                    .blocking(Arc::new(firewall::Local), cx)
                    .placing(
                        places.map(|folder| {
                            Arc::new(places::Local::new(folder)) as Arc<dyn places::Source>
                        }),
                        cx,
                    )
                })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
