//! The Live page over a made-up feed.

use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, test::TestWindowExt as _};

use crate::{
    app::{LIVE_REFRESH, Viewer},
    history::fixture::{self as history, Fixture as History},
    live::fixture::{self, Fixture},
    setup::fixture as setup,
    ui_test::Ui,
};

fn open(ui: &mut Ui, live: Rc<Fixture>) -> (AnyWindowHandle, Entity<Viewer>) {
    let (window, view) = ui.open_view(1100., 640., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                History::of(history::day()),
                setup::Fixture::new(setup::fresh()),
                live,
                window,
                cx,
            )
        })
    });
    ui.window(window, |window, cx| window.click("page-live", cx));
    ui.settle(window);
    (window, view)
}

/// Lets the window ask the feed again.
fn tick(ui: &mut Ui, window: AnyWindowHandle) {
    ui.cx.advance_clock(LIVE_REFRESH);
    ui.settle(window);
}

#[test]
fn with_no_collector_it_points_to_settings() {
    let mut ui = Ui::new();
    let (window, _) = open(&mut ui, Fixture::new());
    ui.assert_snapshot(window, "live_nothing");
}

#[test]
fn the_last_minute_shows_as_it_arrives() {
    let mut ui = Ui::new();
    let live = Fixture::new();
    let (window, view) = open(&mut ui, live.clone());
    live.connect(true);
    live.send(fixture::minute());
    tick(&mut ui, window);
    assert_eq!(
        ui.cx.update(|cx| view.read(cx).recent.len()),
        fixture::minute().len()
    );
    // The service isn't installed, but a collector is serving the feed.
    assert!(ui.window(window, |window, _| window.try_find("recording").is_some()));
    ui.assert_snapshot(window, "live");
}

#[test]
fn what_is_over_a_minute_old_leaves() {
    let mut ui = Ui::new();
    let live = Fixture::new();
    let (window, view) = open(&mut ui, live.clone());
    live.connect(true);
    live.send(fixture::minute());
    tick(&mut ui, window);

    live.pass(30);
    tick(&mut ui, window);
    let left = ui.cx.update(|cx| view.read(cx).recent.len());
    assert!(left > 0 && left < fixture::minute().len());

    live.pass(60);
    live.connect(false);
    tick(&mut ui, window);
    assert_eq!(ui.cx.update(|cx| view.read(cx).recent.len()), 0);
    assert!(!ui.cx.update(|cx| view.read(cx).live_connected));
}
