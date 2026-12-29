//! The Infernal Supervisor viewer: a window onto the history the collector records.
//!
//! It reads the shared history unless its first argument names another database. On the
//! shared history it keeps to one running copy, which stays in the notification area
//! when its window is closed, so it can go on saying when a new program uses the network.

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
mod instance;
mod live;
mod places;
mod setup;
mod theme;
#[cfg(windows)]
mod tray;
#[cfg(test)]
mod ui_test;

use std::{path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use gpui_kit::{
    App, AppContext, Bounds, QuitMode, TaskExt, WindowBounds, WindowOptions, component::TitleBar,
    px, size,
};

use crate::{
    alerts::{Alerts as _, Watch},
    app::Viewer,
    assets::AppAssets,
    history::{History, Local},
    instance::Start,
};

/// How often the app looks for a click on its icon and for another copy asking for the
/// window.
const ASKED: Duration = Duration::from_millis(200);

/// What a window is made from, kept so that one can be opened again after it is closed.
#[derive(Clone)]
struct Parts {
    history: Arc<dyn History>,
    setup: Arc<dyn setup::Setup>,
    /// The folder the databases of places are kept in. Without one, the window does
    /// without them.
    places: Option<PathBuf>,
}

fn main() {
    let database: Option<PathBuf> = std::env::args_os().nth(1).map(Into::into);
    let places = infernal_places::default_folder().ok();
    // A copy opened on another database is for looking at that one, beside any other.
    let instance = match (
        &database,
        places.as_ref().and_then(|folder| folder.parent()),
    ) {
        (None, Some(folder)) => match instance::start(folder) {
            Start::First(instance) => Some(instance),
            Start::Second => return,
        },
        _ => None,
    };
    let mut history = Local::new(database.clone());
    if let Some(folder) = &places {
        history = history.placing(folder.clone());
    }
    let parts = Parts {
        history: Arc::new(history),
        setup: Arc::new(setup::Local::new(database)),
        places,
    };
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            theme::apply(cx);
            let alerts = Rc::new(alerts::Local);
            // The watch belongs to the app, so it goes on with the window closed.
            let watch = {
                let (history, alerts) = (parts.history.clone(), alerts.clone());
                cx.new(|cx| Watch::new(history, alerts, cx))
            };
            let tray = tray(cx);
            if tray.is_some() {
                // Closing the window leaves the app behind its icon, and says so once.
                cx.set_quit_mode(QuitMode::Explicit);
                let mut said = false;
                cx.on_window_closed(move |cx, _| {
                    if cx.windows().is_empty() && !std::mem::replace(&mut said, true) {
                        alerts.tell(
                            "Infernal Supervisor is still running",
                            "Its icon in the notification area opens it again or quits it.",
                        );
                    }
                })
                .detach();
            }
            open(&parts, cx);
            cx.activate(true);
            cx.spawn(async move |cx| {
                let _watch = watch;
                loop {
                    cx.background_executor().timer(ASKED).await;
                    let asked = asked(tray.as_ref());
                    let again = instance.as_ref().is_some_and(instance::Instance::asked);
                    cx.update(|cx| match asked {
                        Some(Asked::Quit) => cx.quit(),
                        Some(Asked::Open) => show(&parts, cx),
                        None if again => show(&parts, cx),
                        None => {}
                    });
                }
            })
            .detach();
        });
}

/// What the person asked of the icon.
#[derive(Clone, Copy)]
enum Asked {
    Open,
    Quit,
}

#[cfg(windows)]
type Tray = tray::Tray;
#[cfg(not(windows))]
type Tray = ();

/// The icon in the notification area, if it could be put there. Without it the app
/// quits with its window, since nothing would bring the window back.
#[cfg(windows)]
fn tray(_: &mut App) -> Option<Tray> {
    match tray::Tray::new() {
        Ok(tray) => Some(tray),
        Err(error) => {
            eprintln!("No icon in the notification area: {error:#}");
            None
        }
    }
}

#[cfg(not(windows))]
fn tray(_: &mut App) -> Option<Tray> {
    None
}

#[cfg(windows)]
fn asked(tray: Option<&Tray>) -> Option<Asked> {
    tray?.take().map(|asked| match asked {
        tray::Asked::Open => Asked::Open,
        tray::Asked::Quit => Asked::Quit,
    })
}

#[cfg(not(windows))]
fn asked(_: Option<&Tray>) -> Option<Asked> {
    None
}

/// Brings the window to the front, opening one if it was closed.
fn show(parts: &Parts, cx: &mut App) {
    match cx.windows().first() {
        Some(window) => {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
        None => open(parts, cx),
    }
}

fn open(parts: &Parts, cx: &mut App) {
    let parts = parts.clone();
    let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // Narrower than this, the table's fixed columns leave no room for a destination's name.
        window_min_size: Some(size(px(1040.), px(560.))),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                parts.history,
                parts.setup,
                Rc::new(live::Local::new()),
                window,
                cx,
            )
            .identifying(Arc::new(identity::Local))
            .blocking(Arc::new(firewall::Local), cx)
            .placing(
                parts
                    .places
                    .map(|folder| Arc::new(places::Local::new(folder)) as Arc<dyn places::Source>),
                cx,
            )
        })
    })
    .detach_and_log_err(cx);
}
