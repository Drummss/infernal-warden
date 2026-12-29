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
    ui.open_view(1180., 760., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup,
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
        })
    })
}

/// How many programs the window's history holds.
fn programs(ui: &mut Ui, view: &Entity<Viewer>) -> usize {
    ui.cx
        .update(|cx| view.read(cx).history().map_or(0, |read| read.usage.len()))
}

fn click(ui: &mut Ui, window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    ui.window(window, |window, cx| window.click(id, cx));
    ui.settle(window);
}

fn search(ui: &mut Ui, window: AnyWindowHandle, view: &Entity<Viewer>, text: &str) {
    let input = ui.cx.update(|cx| view.read(cx).search.clone());
    ui.window(window, |window, cx| {
        input.update(cx, |state, cx| state.set_value(text.to_owned(), window, cx));
    });
    ui.settle(window);
}

fn shows(ui: &mut Ui, window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) -> bool {
    let id = id.into();
    ui.window(window, |window, _| window.try_find(id).is_some())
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
    assert_eq!(ui.cx.update(|cx| view.read(cx).period), Period::Hour);
    assert_eq!(programs(&mut ui, &view), 1);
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
    assert_eq!(programs(&mut ui, &view), 1);

    history.set(fixture::day());
    ui.cx.advance_clock(REFRESH);
    ui.settle(window);
    assert_eq!(programs(&mut ui, &view), 3);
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

#[test]
fn a_search_narrows_the_list_to_what_matches() {
    let mut ui = Ui::new();
    let (window, view) = open(&mut ui, Fixture::of(fixture::day()));
    search(&mut ui, window, &view, "storage");
    // Only the sync client reaches a destination with that in its name.
    assert!(!shows(&mut ui, window, ("program", 0usize)));
    assert!(shows(&mut ui, window, ("program", 1usize)));
    assert!(!shows(&mut ui, window, ("program", 2usize)));
    ui.assert_snapshot(window, "viewer_search");

    search(&mut ui, window, &view, "no such thing");
    assert!(!shows(&mut ui, window, ("program", 1usize)));
    ui.assert_snapshot(window, "viewer_search_nothing");

    search(&mut ui, window, &view, "");
    assert!(shows(&mut ui, window, ("program", 0usize)));
}

#[test]
fn destinations_show_the_programs_that_reached_them() {
    let mut ui = Ui::new();
    let mut usage = fixture::day();
    // The sync client reaches the browser's busiest destination too.
    usage[1] = fixture::program(
        SYNC,
        &[
            (
                "storage.example.com",
                fixture::totals(5_600_000, 720_000, 3, &[443]),
            ),
            (
                "video.example.com",
                fixture::totals(90_000, 12_000, 1, &[443]),
            ),
        ],
    );
    let (window, view) = open(&mut ui, Fixture::of(usage));
    click(&mut ui, window, "page-destinations");
    // It opens on the destination most was sent to.
    ui.assert_snapshot(window, "destinations_page");

    click(&mut ui, window, ("destination", 1usize));
    assert_eq!(
        ui.cx
            .update(|cx| view.read(cx).selected_destination.clone())
            .as_deref(),
        Some("storage.example.com")
    );
}

#[test]
fn first_contacts_are_listed_newest_first() {
    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    history.contact(
        Duration::from_secs(5 * 60),
        FIREFOX,
        "cdn.example.net",
        false,
    );
    history.contact(
        Duration::from_secs(3 * 60 * 60),
        r"C:\Tools\updater.exe",
        "updates.example.com",
        true,
    );
    // Outside the 24 hours the window opens on.
    history.contact(
        Duration::from_secs(3 * 24 * 60 * 60),
        SYNC,
        "old.example.com",
        false,
    );
    let (window, view) = open(&mut ui, history);
    click(&mut ui, window, "page-new");
    assert_eq!(
        ui.cx
            .update(|cx| view.read(cx).history().map(|read| read.contacts.len())),
        Some(2)
    );
    ui.assert_snapshot(window, "new_page");

    click(&mut ui, window, "period-week");
    assert_eq!(
        ui.cx
            .update(|cx| view.read(cx).history().map(|read| read.contacts.len())),
        Some(3)
    );
}

#[test]
fn a_period_with_no_first_contacts_says_nothing_is_new() {
    let mut ui = Ui::new();
    let (window, _) = open(&mut ui, Fixture::of(fixture::day()));
    click(&mut ui, window, "page-new");
    ui.assert_snapshot(window, "new_page_nothing");
}

#[test]
fn first_contacts_while_open_are_counted_until_the_new_page_is_looked_at() {
    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    // Already in the history when the window opens, so not news.
    history.contact(
        Duration::from_secs(60 * 60),
        FIREFOX,
        "cdn.example.net",
        false,
    );
    let (window, view) = open(&mut ui, history.clone());
    assert_eq!(ui.cx.update(|cx| view.read(cx).unseen), 0);

    history.contact(Duration::ZERO, FIREFOX, "fonts.example.org", false);
    history.contact(
        Duration::ZERO,
        r"C:\Tools\updater.exe",
        "updates.example.com",
        true,
    );
    ui.cx.advance_clock(REFRESH);
    ui.settle(window);
    assert_eq!(ui.cx.update(|cx| view.read(cx).unseen), 2);
    ui.assert_snapshot(window, "viewer_unseen");

    // The same contacts read again are not news, and a longer period's older ones aren't.
    history.contact(
        Duration::from_secs(3 * 24 * 60 * 60),
        SYNC,
        "old.example.com",
        true,
    );
    click(&mut ui, window, "period-week");
    assert_eq!(ui.cx.update(|cx| view.read(cx).unseen), 2);

    click(&mut ui, window, "page-new");
    assert_eq!(ui.cx.update(|cx| view.read(cx).unseen), 0);
}

#[test]
fn a_program_shows_who_made_it_once_that_is_known() {
    use crate::identity::{Identity, Signature, fixture::Fixture as Identities};

    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    let identities = Identities::new([
        (
            FIREFOX,
            Identity {
                description: Some(String::from("Firefox")),
                company: Some(String::from("Mozilla Corporation")),
                signature: Signature::Signed(String::from("Mozilla Corporation")),
            },
        ),
        (
            SYNC,
            Identity {
                description: None,
                company: None,
                signature: Signature::Unsigned,
            },
        ),
    ]);
    let (window, view) = ui.open_view(1180., 760., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup::Fixture::new(setup::running()),
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
            .identifying(identities)
        })
    });
    ui.settle(window);
    // The two with files were asked about; `System` has none.
    assert_eq!(ui.cx.update(|cx| view.read(cx).identified.len()), 2);
    ui.assert_snapshot(window, "viewer_identified");

    click(&mut ui, window, ("program", 1usize));
    ui.assert_snapshot(window, "viewer_unsigned");
}

fn open_blocking(
    ui: &mut Ui,
    firewall: Arc<crate::firewall::fixture::Fixture>,
) -> (AnyWindowHandle, Entity<Viewer>) {
    let history = Fixture::of(fixture::day());
    // Tall enough for Settings to show the blocked programs under everything else.
    let opened = ui.open_view(1180., 1000., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup::Fixture::new(setup::running()),
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
            .blocking(firewall, cx)
        })
    });
    ui.settle(opened.0);
    opened
}

#[test]
fn a_program_is_blocked_and_let_back_on_from_its_details() {
    let mut ui = Ui::new();
    let firewall = crate::firewall::fixture::Fixture::new(&[]);
    let (window, view) = open_blocking(&mut ui, firewall.clone());
    let blocked = |ui: &mut Ui| ui.cx.update(|cx| view.read(cx).blocked.clone());
    assert!(blocked(&mut ui).is_empty());

    click(&mut ui, window, "block");
    assert_eq!(blocked(&mut ui), [FIREFOX]);
    ui.assert_snapshot(window, "viewer_blocked");

    // Settings lists it, with a way back.
    click(&mut ui, window, "page-settings");
    ui.assert_snapshot(window, "settings_blocked");
    click(&mut ui, window, "unblock-0");
    assert!(blocked(&mut ui).is_empty());
}

#[test]
fn a_block_that_fails_says_why() {
    let mut ui = Ui::new();
    let firewall = crate::firewall::fixture::Fixture::new(&[]);
    firewall.fail("Windows didn't give administrator rights, so nothing was changed");
    let (window, view) = open_blocking(&mut ui, firewall);
    click(&mut ui, window, "block");
    assert!(ui.cx.update(|cx| view.read(cx).blocked.is_empty()));
    assert!(ui.cx.update(|cx| view.read(cx).block_problem.is_some()));
    ui.assert_snapshot(window, "viewer_block_failed");
}

#[test]
fn what_has_no_file_of_its_own_has_no_block_button() {
    let mut ui = Ui::new();
    let firewall = crate::firewall::fixture::Fixture::new(&[]);
    let (window, _) = open_blocking(&mut ui, firewall);
    assert!(shows(&mut ui, window, "block"));
    // `System` is the third program.
    click(&mut ui, window, ("program", 2usize));
    assert!(!shows(&mut ui, window, "block"));
}

#[test]
fn destinations_say_where_they_are_once_the_databases_are_fetched() {
    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    history.place(
        "video.example.com",
        "US",
        "United States",
        "Example Video Inc.",
    );
    history.place(
        "telemetry.example.net",
        "DE",
        "Germany",
        "Example Hosting GmbH",
    );
    let (window, view) = open(&mut ui, history);
    ui.assert_snapshot(window, "viewer_places");

    click(&mut ui, window, "page-destinations");
    ui.assert_snapshot(window, "destinations_places");
    // A search finds destinations by where they are.
    search(&mut ui, window, &view, "germany");
    assert!(!shows(&mut ui, window, ("destination", 0usize)));
}

#[test]
fn settings_fetches_the_databases_of_places() {
    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    let places = crate::places::fixture::Fixture::new(false);
    let (window, view) = ui.open_view(1180., 1000., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup::Fixture::new(setup::running()),
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
            .placing(Some(places as _), cx)
        })
    });
    ui.settle(window);
    click(&mut ui, window, "page-settings");
    ui.assert_snapshot(window, "settings_places_none");

    click(&mut ui, window, "places-fetch");
    let fetched = ui
        .cx
        .update(|cx| view.read(cx).places_status.clone())
        .and_then(|status| status.fetched);
    assert!(fetched.is_some());
}

#[test]
fn a_fetch_that_fails_says_why() {
    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    let places = crate::places::fixture::Fixture::new(false);
    places.fail("The databases couldn't be fetched: the server can't be reached");
    let (window, view) = ui.open_view(1180., 1000., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup::Fixture::new(setup::running()),
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
            .placing(Some(places as _), cx)
        })
    });
    ui.settle(window);
    click(&mut ui, window, "page-settings");
    click(&mut ui, window, "places-fetch");
    assert!(ui.cx.update(|cx| view.read(cx).places_problem.is_some()));
    ui.assert_snapshot(window, "settings_places_failed");
}

#[test]
fn old_databases_of_places_are_pointed_out_and_fetched_from_the_strip() {
    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    let places = crate::places::fixture::Fixture::aged(40);
    let (window, view) = ui.open_view(1180., 760., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup::Fixture::new(setup::running()),
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
            .placing(Some(places as _), cx)
        })
    });
    ui.settle(window);
    let advised = |ui: &mut Ui| ui.cx.update(|cx| view.read(cx).advice().is_some());
    assert!(advised(&mut ui));
    ui.assert_snapshot(window, "viewer_advice_places");

    click(&mut ui, window, "advice-act");
    assert!(!advised(&mut ui));
}

#[test]
fn another_installed_version_is_pointed_out_until_dismissed() {
    let mut ui = Ui::new();
    let (window, view) = open_with(
        &mut ui,
        Fixture::of(fixture::day()),
        setup::Fixture::new(setup::outdated()),
    );
    ui.settle(window);
    let advised = |ui: &mut Ui| ui.cx.update(|cx| view.read(cx).advice().is_some());
    assert!(advised(&mut ui));
    ui.assert_snapshot(window, "viewer_advice_programs");

    click(&mut ui, window, "advice-dismiss");
    assert!(!advised(&mut ui));
}

#[test]
fn nothing_is_pointed_out_when_all_is_current() {
    let mut ui = Ui::new();
    let (_, view) = open(&mut ui, Fixture::of(fixture::day()));
    assert!(ui.cx.update(|cx| view.read(cx).advice().is_none()));
}

/// The window with everything it can know about a program, which the README shows.
#[test]
fn a_program_with_everything_known_about_it() {
    use crate::identity::{Identity, Signature, fixture::Fixture as Identities};

    let mut ui = Ui::new();
    let history = Fixture::of(fixture::day());
    history.place(
        "video.example.com",
        "US",
        "United States",
        "Example Video Inc.",
    );
    history.place("api.example.org", "NL", "Netherlands", "Example Cloud B.V.");
    history.place(
        "telemetry.example.net",
        "DE",
        "Germany",
        "Example Hosting GmbH",
    );
    history.place(
        "203.0.113.40",
        "SG",
        "Singapore",
        "Example Transit Pte. Ltd.",
    );
    let identities = Identities::new([(
        FIREFOX,
        Identity {
            description: Some(String::from("Firefox")),
            company: Some(String::from("Mozilla Corporation")),
            signature: Signature::Signed(String::from("Mozilla Corporation")),
        },
    )]);
    let firewall = crate::firewall::fixture::Fixture::new(&[]);
    let (window, _) = ui.open_view(1180., 760., move |window, cx| {
        cx.new(|cx| {
            Viewer::new(
                history,
                setup::Fixture::new(setup::running()),
                crate::live::fixture::Fixture::new(),
                window,
                cx,
            )
            .identifying(identities)
            .blocking(firewall, cx)
        })
    });
    ui.settle(window);
    ui.assert_snapshot(window, "viewer_everything");
}
