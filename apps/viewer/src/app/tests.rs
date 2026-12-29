//! The window over a made-up history: what it opens on, and what choosing a program or a
//! period and the collector recording more change.

use std::{sync::Arc, time::Duration};

use anyhow::anyhow;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, test::TestWindowExt as _};

use super::{Period, REFRESH, Shown, Viewer};
use crate::{
    history::fixture::{self, Fixture},
    setup::fixture as setup,
    ui_test::Ui,
};

const FIREFOX: &str = r"C:\Program Files\Mozilla Firefox\firefox.exe";
const SYNC: &str = r"C:\Users\you\AppData\Local\Sync\sync-client.exe";

fn open(ui: &mut Ui, history: Arc<Fixture>) -> (AnyWindowHandle, Entity<Viewer>) {
    open_with(ui, history, setup::Fixture::new(setup::running()))
}

pub(crate) fn open_with(
    ui: &mut Ui,
    history: Arc<Fixture>,
    setup: Arc<setup::Fixture>,
) -> (AnyWindowHandle, Entity<Viewer>) {
    ui.open_view(1100., 640., move |_, cx| {
        cx.new(|cx| Viewer::new(history, setup, crate::live::fixture::Fixture::new(), cx))
    })
}

fn selected(ui: &mut Ui, view: &Entity<Viewer>) -> Option<String> {
    ui.cx.update(|cx| view.read(cx).selected.clone())
}

#[test]
fn it_opens_on_the_program_that_sent_most() {
    let mut ui = Ui::new();
    let (window, view) = open(&mut ui, Fixture::of(fixture::day()));
    assert_eq!(selected(&mut ui, &view).as_deref(), Some(FIREFOX));
    ui.assert_snapshot(window, "viewer");
}

#[test]
fn a_click_on_a_program_shows_its_destinations() {
    let mut ui = Ui::new();
    let (window, view) = open(&mut ui, Fixture::of(fixture::day()));
    ui.window(window, |window, cx| window.click(("program", 1usize), cx));
    assert_eq!(selected(&mut ui, &view).as_deref(), Some(SYNC));
    ui.assert_snapshot(window, "viewer_second_program");
}

#[test]
fn a_program_with_no_path_shows_its_name_alone() {
    let mut ui = Ui::new();
    let (window, _) = open(&mut ui, Fixture::of(fixture::day()));
    ui.window(window, |window, cx| window.click(("program", 2usize), cx));
    ui.assert_snapshot(window, "viewer_system");
}

#[test]
fn a_period_reads_that_far_back() {
    let mut ui = Ui::new();
    // The last hour holds only the sync client; further back, the whole day.
    let history = Fixture::new(|back| {
        let mut usage = fixture::day();
        if back <= Duration::from_secs(2 * 60 * 60) {
            usage.retain(|program| program.program == SYNC);
        }
        Ok(Some(usage))
    });
    let (window, view) = open(&mut ui, history);
    assert_eq!(selected(&mut ui, &view).as_deref(), Some(FIREFOX));

    ui.window(window, |window, cx| window.click("period-hour", cx));
    ui.settle(window);
    let (period, programs) = ui.cx.update(|cx| {
        let view = view.read(cx);
        (view.period, view.usage().len())
    });
    assert_eq!(period, Period::Hour);
    assert_eq!(programs, 1);
    // Firefox isn't in the last hour, so the choice moves to what is.
    assert_eq!(selected(&mut ui, &view).as_deref(), Some(SYNC));
}

#[test]
fn what_the_collector_records_shows_on_the_next_read() {
    let mut ui = Ui::new();
    let history = Fixture::of(vec![fixture::program(
        SYNC,
        &[("storage.example.com", fixture::totals(10, 20, 1, &[443]))],
    )]);
    let (window, view) = open(&mut ui, history.clone());
    assert_eq!(ui.cx.update(|cx| view.read(cx).usage().len()), 1);

    history.set(fixture::day());
    ui.cx.advance_clock(REFRESH);
    ui.settle(window);
    assert_eq!(ui.cx.update(|cx| view.read(cx).usage().len()), 3);
    // The program chosen before is still in the history, so it stays chosen.
    assert_eq!(selected(&mut ui, &view).as_deref(), Some(SYNC));
}

#[test]
fn a_history_never_recorded_says_how_to_start_one() {
    let mut ui = Ui::new();
    let (window, view) = open(&mut ui, Fixture::new(|_| Ok(None)));
    assert!(
        ui.cx
            .update(|cx| matches!(view.read(cx).shown, Shown::NoHistory))
    );
    ui.assert_snapshot(window, "viewer_no_history");
}

#[test]
fn a_quiet_period_says_nothing_left() {
    let mut ui = Ui::new();
    let (window, view) = open(&mut ui, Fixture::of(Vec::new()));
    assert_eq!(selected(&mut ui, &view), None);
    ui.assert_snapshot(window, "viewer_nothing");
}

#[test]
fn a_history_that_can_t_be_read_says_why() {
    let mut ui = Ui::new();
    let history = Fixture::new(|_| {
        Err(anyhow!("unable to open database file")
            .context(r"opening C:\ProgramData\Infernal Supervisor\history.db"))
    });
    let (window, view) = open(&mut ui, history);
    let why = ui.cx.update(|cx| match &view.read(cx).shown {
        Shown::Failed(why) => why.clone(),
        _ => String::new(),
    });
    assert_eq!(
        why,
        r"opening C:\ProgramData\Infernal Supervisor\history.db: unable to open database file"
    );
    ui.assert_snapshot(window, "viewer_failed");
}
