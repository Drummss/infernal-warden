//! The welcome, recording without installing, later versions and starting at sign-in,
//! over made-up parts.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, test::TestWindowExt as _};
use infernal_install::setup::Action;

use super::{RECORDING_PATIENCE, Update};
use crate::{
    app::{Page, Viewer},
    history::fixture::{self as history, Fixture as History},
    live::fixture::Fixture as Live,
    prefs::Prefs,
    recording::fixture::Fixture as Recorder,
    setup::fixture::{self as setup, Fixture as Setup},
    startup::fixture::Fixture as Startup,
    ui_test::Ui,
    updates::fixture::Fixture as Updates,
};

/// The made-up parts a window is opened over.
struct Parts {
    setup: Arc<Setup>,
    live: Rc<Live>,
    recorder: Arc<Recorder>,
    updates: Arc<Updates>,
    startup: Arc<Startup>,
    /// Whether the app was started again.
    restarted: Rc<Cell<bool>>,
}

/// A window over `components`, remembering `prefs`.
fn open(
    ui: &mut Ui,
    components: setup::Components,
    prefs: Prefs,
) -> (AnyWindowHandle, Entity<Viewer>, Parts) {
    let parts = Parts {
        setup: Setup::new(components),
        live: Live::new(),
        recorder: Recorder::new(),
        updates: Updates::new(),
        startup: Startup::new(),
        restarted: Rc::new(Cell::new(false)),
    };
    let (setup, live, recorder, updates, startup, restarted) = (
        parts.setup.clone(),
        parts.live.clone(),
        parts.recorder.clone(),
        parts.updates.clone(),
        parts.startup.clone(),
        parts.restarted.clone(),
    );
    let (window, view) = ui.open_view(1180., 1000., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(History::of(history::day()), setup, live, window, cx)
                .remembering(prefs)
                .recording(recorder)
                .restarting(Rc::new(move |_| restarted.set(true)))
                .starting(startup, cx)
                .updating(updates, cx)
        })
    });
    ui.settle(window);
    (window, view, parts)
}

/// What a returning person's app remembers.
fn welcomed() -> Prefs {
    let mut prefs = Prefs::default();
    prefs.welcomed = true;
    prefs
}

fn click(ui: &mut Ui, window: AnyWindowHandle, id: &'static str) {
    ui.window(window, |window, cx| window.click(id, cx));
    ui.settle(window);
}

fn shows(ui: &mut Ui, window: AnyWindowHandle, id: &'static str) -> bool {
    ui.window(window, |window, _| window.try_find(id).is_some())
}

fn settings(ui: &mut Ui, window: AnyWindowHandle) {
    click(ui, window, "page-settings");
}

#[test]
fn a_first_run_with_nothing_installed_is_welcomed() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::fresh(), Prefs::default());
    assert!(ui.cx.update(|cx| view.read(cx).welcoming()));
    ui.assert_snapshot(window, "welcome");

    click(&mut ui, window, "welcome-later");
    assert!(!ui.cx.update(|cx| view.read(cx).welcoming()));
    assert!(parts.setup.asked.lock().unwrap().is_empty());
    assert!(parts.recorder.asked.lock().unwrap().is_empty());
    // Nothing was looked for: nobody allowed it.
    assert!(parts.updates.asked.lock().unwrap().is_empty());
}

#[test]
fn nobody_is_welcomed_twice_or_once_installed() {
    let mut ui = Ui::new();
    let (_, view, _) = open(&mut ui, setup::fresh(), welcomed());
    assert!(!ui.cx.update(|cx| view.read(cx).welcoming()));
    let (_, view, _) = open(&mut ui, setup::running(), Prefs::default());
    assert!(!ui.cx.update(|cx| view.read(cx).welcoming()));
}

#[test]
fn the_welcome_installs_both_programs() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::fresh(), Prefs::default());
    click(&mut ui, window, "welcome-install");
    assert_eq!(
        *parts.setup.asked.lock().unwrap(),
        [(Action::Install, None)]
    );
    assert!(!ui.cx.update(|cx| view.read(cx).welcoming()));
}

#[test]
fn the_welcome_starts_recording_without_installing() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::fresh(), Prefs::default());
    click(&mut ui, window, "welcome-record");
    assert_eq!(*parts.recorder.asked.lock().unwrap(), ["start"]);

    // The collector's feed arrives, so nothing is wrong.
    parts.live.connect(true);
    ui.cx.advance_clock(RECORDING_PATIENCE);
    ui.settle(window);
    assert_eq!(
        ui.cx.update(|cx| view.read(cx).record_problem.clone()),
        None
    );

    settings(&mut ui, window);
    ui.assert_snapshot(window, "settings_recording");
    click(&mut ui, window, "record-stop");
    assert_eq!(*parts.recorder.asked.lock().unwrap(), ["start", "stop"]);
}

#[test]
fn a_collector_that_never_records_is_pointed_out() {
    let mut ui = Ui::new();
    let (window, view, _) = open(&mut ui, setup::fresh(), welcomed());
    settings(&mut ui, window);
    click(&mut ui, window, "record-start");
    ui.cx.advance_clock(RECORDING_PATIENCE);
    ui.settle(window);
    assert_eq!(
        ui.cx
            .update(|cx| view.read(cx).record_problem.clone())
            .as_deref(),
        Some("The collector started, and isn't recording.")
    );
}

#[test]
fn being_refused_rights_to_record_says_so() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::fresh(), welcomed());
    parts
        .recorder
        .fail("Windows didn't give administrator rights, so nothing was started");
    settings(&mut ui, window);
    click(&mut ui, window, "record-start");
    assert_eq!(
        ui.cx
            .update(|cx| view.read(cx).record_problem.clone())
            .as_deref(),
        Some("Windows didn't give administrator rights, so nothing was started")
    );
}

#[test]
fn recording_by_hand_isn_t_offered_once_the_collector_is_installed() {
    let mut ui = Ui::new();
    let (window, _, _) = open(&mut ui, setup::running(), welcomed());
    settings(&mut ui, window);
    assert!(!shows(&mut ui, window, "record-start"));
    assert!(!shows(&mut ui, window, "record-stop"));
}

#[test]
fn nothing_is_looked_for_until_asked() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::running(), welcomed());
    assert!(parts.updates.asked.lock().unwrap().is_empty());
    assert_eq!(
        ui.cx.update(|cx| view.read(cx).update.clone()),
        Update::Unknown
    );

    settings(&mut ui, window);
    click(&mut ui, window, "update-check");
    assert_eq!(*parts.updates.asked.lock().unwrap(), ["check"]);
    assert_eq!(
        ui.cx.update(|cx| view.read(cx).update.clone()),
        Update::Current
    );
    ui.assert_snapshot(window, "settings_updates_current");
}

#[test]
fn a_later_version_is_offered_and_installing_it_restarts_the_app() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::running(), welcomed());
    parts.updates.publish("0.3.0");
    settings(&mut ui, window);
    click(&mut ui, window, "update-check");
    assert_eq!(
        ui.cx.update(|cx| view.read(cx).update.clone()),
        Update::Available(String::from("0.3.0"))
    );
    ui.assert_snapshot(window, "settings_update_available");

    // The other pages say so too, in the strip under the toolbar.
    click(&mut ui, window, "page-programs");
    ui.assert_snapshot(window, "viewer_advice_update");

    assert!(!parts.restarted.get());
    click(&mut ui, window, "advice-act");
    assert_eq!(*parts.updates.asked.lock().unwrap(), ["check", "install"]);
    assert!(parts.restarted.get());
}

#[test]
fn an_update_that_fails_says_why_and_restarts_nothing() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::running(), welcomed());
    parts.updates.publish("0.3.0");
    settings(&mut ui, window);
    click(&mut ui, window, "update-check");
    parts
        .updates
        .fail("The release's signature doesn't match its manifest");
    click(&mut ui, window, "update-install");
    assert_eq!(
        ui.cx.update(|cx| view.read(cx).update.clone()),
        Update::Failed(String::from(
            "The release's signature doesn't match its manifest"
        ))
    );
    assert!(!parts.restarted.get());
    ui.assert_snapshot(window, "settings_update_failed");
}

#[test]
fn allowed_to_the_app_looks_for_a_later_version_by_itself() {
    let mut ui = Ui::new();
    let mut prefs = welcomed();
    prefs.checks_updates = true;
    let (window, view, parts) = open(&mut ui, setup::running(), prefs);
    assert_eq!(*parts.updates.asked.lock().unwrap(), ["check"]);

    // And stops when that is taken back.
    settings(&mut ui, window);
    click(&mut ui, window, "update-automatic");
    assert!(!ui.cx.update(|cx| view.read(cx).checks_updates()));
    assert_eq!(*parts.updates.asked.lock().unwrap(), ["check"]);
}

#[test]
fn the_welcome_s_switch_allows_looking_and_looks_at_once() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::fresh(), Prefs::default());
    click(&mut ui, window, "welcome-updates");
    assert!(ui.cx.update(|cx| view.read(cx).checks_updates()));
    assert_eq!(*parts.updates.asked.lock().unwrap(), ["check"]);
    // The welcome is still there to answer.
    assert!(ui.cx.update(|cx| view.read(cx).welcoming()));
}

#[test]
fn the_installed_viewer_can_start_at_sign_in() {
    let mut ui = Ui::new();
    let (window, view, parts) = open(&mut ui, setup::running(), welcomed());
    assert_eq!(ui.cx.update(|cx| view.read(cx).starts), Some(false));
    settings(&mut ui, window);
    click(&mut ui, window, "startup-toggle");
    assert_eq!(ui.cx.update(|cx| view.read(cx).starts), Some(true));
    assert!(crate::startup::Startup::enabled(&*parts.startup));
    assert_eq!(ui.cx.update(|cx| view.read(cx).page), Page::Settings);
}

#[test]
fn a_copy_that_isn_t_installed_isn_t_offered_starting_at_sign_in() {
    let mut ui = Ui::new();
    let (window, _, _) = open(&mut ui, setup::fresh(), welcomed());
    settings(&mut ui, window);
    assert!(!shows(&mut ui, window, "startup-toggle"));
}
