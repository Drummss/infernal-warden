//! The Settings page over a made-up install: what it offers for each state, and that its
//! buttons ask for the right change.

use std::sync::Arc;

use gpui_kit::{AnyWindowHandle, Entity, test::TestWindowExt as _};
use infernal_install::{Component, ServiceState, setup::Action};

use crate::{
    app::{Page, Viewer, tests::open_with},
    history::fixture::{self as history, Fixture as History},
    setup::fixture::{self, Fixture},
    ui_test::Ui,
};

fn open(ui: &mut Ui, setup: Arc<Fixture>) -> (AnyWindowHandle, Entity<Viewer>) {
    let (window, view) = open_with(ui, History::of(history::day()), setup);
    ui.window(window, |window, cx| window.click("page-settings", cx));
    ui.settle(window);
    (window, view)
}

fn click(ui: &mut Ui, window: AnyWindowHandle, id: &'static str) {
    ui.window(window, |window, cx| window.click(id, cx));
    ui.settle(window);
}

#[test]
fn the_toolbar_s_light_opens_settings() {
    let mut ui = Ui::new();
    let (window, view) = open_with(
        &mut ui,
        History::of(history::day()),
        Fixture::new(fixture::running()),
    );
    click(&mut ui, window, "recording");
    assert_eq!(ui.cx.update(|cx| view.read(cx).page), Page::Settings);
}

#[test]
fn an_install_shows_where_it_is_and_that_it_runs() {
    let mut ui = Ui::new();
    let (window, _) = open(&mut ui, Fixture::new(fixture::running()));
    ui.assert_snapshot(window, "settings_running");
}

#[test]
fn nothing_installed_offers_to_install_everything_at_once() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::fresh());
    let (window, view) = open(&mut ui, setup.clone());
    ui.assert_snapshot(window, "settings_fresh");
    // A part has no card of its own until it is installed.
    assert!(ui.window(window, |window, _| {
        window.try_find("collector-install").is_none()
    }));

    click(&mut ui, window, "product-install");
    assert_eq!(*setup.asked.lock().unwrap(), [(Action::Install, None)]);
    // The page asks again at once, and shows the service the install started.
    let service = ui.cx.update(|cx| {
        view.read(cx)
            .components
            .clone()
            .and_then(Result::ok)
            .map(|components| components.service)
    });
    assert_eq!(service, Some(ServiceState::Running));
    assert!(ui.window(window, |window, _| {
        window.try_find("collector-stop").is_some()
    }));
}

#[test]
fn an_older_install_offers_this_copy_s_version_for_both() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::outdated());
    let (window, _) = open(&mut ui, setup.clone());
    ui.assert_snapshot(window, "settings_outdated");

    click(&mut ui, window, "collector-start");
    click(&mut ui, window, "product-install");
    assert_eq!(
        *setup.asked.lock().unwrap(),
        [
            (Action::Start, Some(Component::Collector)),
            (Action::Install, None),
        ]
    );
}

#[test]
fn each_installed_part_can_be_repaired_by_itself() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::running());
    let (window, _) = open(&mut ui, setup.clone());
    click(&mut ui, window, "collector-install");
    click(&mut ui, window, "viewer-install");
    assert_eq!(
        *setup.asked.lock().unwrap(),
        [
            (Action::Install, Some(Component::Collector)),
            (Action::Install, Some(Component::Viewer)),
        ]
    );
}

#[test]
fn half_an_install_offers_to_finish_or_remove_it() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::Components {
        viewer: None,
        ..fixture::outdated()
    });
    let (window, _) = open(&mut ui, setup.clone());
    ui.assert_snapshot(window, "settings_partly");
    assert!(ui.window(window, |window, _| {
        window.try_find("viewer-install").is_none()
    }));

    click(&mut ui, window, "product-install");
    click(&mut ui, window, "product-uninstall");
    assert_eq!(
        *setup.asked.lock().unwrap(),
        [(Action::Install, None), (Action::Uninstall, None)]
    );
}

#[test]
fn a_change_that_fails_says_why() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::running());
    setup.fail("Windows didn't give administrator rights, so nothing was changed");
    let (window, view) = open(&mut ui, setup);
    click(&mut ui, window, "collector-stop");
    assert_eq!(
        ui.cx
            .update(|cx| view.read(cx).change_problem.clone())
            .as_deref(),
        Some("Windows didn't give administrator rights, so nothing was changed")
    );
    ui.assert_snapshot(window, "settings_failed");
}

#[test]
fn a_copy_with_no_collector_beside_it_can_t_install() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::Components {
        has_source: false,
        ..fixture::fresh()
    });
    let (window, _) = open(&mut ui, setup);
    assert!(ui.window(window, |window, _| {
        window.try_find("product-install").is_none()
    }));
}

#[test]
fn an_installed_copy_with_no_collector_beside_it_can_t_repair() {
    let mut ui = Ui::new();
    let setup = Fixture::new(fixture::Components {
        has_source: false,
        ..fixture::running()
    });
    let (window, _) = open(&mut ui, setup);
    assert!(ui.window(window, |window, _| {
        window.try_find("collector-stop").is_some()
    }));
    assert!(ui.window(window, |window, _| {
        window.try_find("collector-install").is_none()
    }));
}
