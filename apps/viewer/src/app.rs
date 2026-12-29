//! The window: a toolbar with its pages, and under it the page chosen. Programs and
//! Destinations show the history over a period from either side, New lists first
//! contacts, Live follows the collector's feed, and Settings manages what is installed.
//!
//! The history is read again every few seconds, off the window's thread, so what the
//! collector records while the window is open shows without asking.

mod destinations_page;
mod live_page;
mod new_page;
mod programs_page;
mod settings_page;
#[cfg(test)]
pub(crate) mod tests;

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement as _, Styled, Subscription, Task,
    TestSupportExt as _, Window,
    assets::IconName,
    component::{
        TitleBar, h_flex,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
        v_flex,
    },
    div, px, relative,
};
use infernal_install::{Component, ServiceState, setup::Action};
use infernal_net::live::Activity;

use crate::{
    alerts::Alerts,
    components::{ProgramRow, Segmented, icon, notice},
    firewall::{self, Firewall},
    history::{History, Read},
    identity::{self, Identities, Identity},
    live::Live,
    places,
    setup::{Components, Setup},
    theme::{self, color},
};

/// How often the history is read again.
const REFRESH: Duration = Duration::from_secs(5);

/// How often what is installed, and how the service is doing, is asked again.
const SETUP_REFRESH: Duration = Duration::from_secs(3);

/// How long after a first contact the history may take to hold it: the collector writes
/// each minute as it ends, and files a contact under the minute it began in.
const CONTACT_DELAY: Duration = Duration::from_secs(3 * 60);

/// How often the live feed is asked what arrived.
const LIVE_REFRESH: Duration = Duration::from_millis(500);
/// How far back the Live page looks.
const LIVE_WINDOW: Duration = Duration::from_secs(60);

/// What the window shows under its toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Programs,
    Destinations,
    New,
    Live,
    Settings,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::Programs,
        Page::Destinations,
        Page::New,
        Page::Live,
        Page::Settings,
    ];

    /// Its tab's id.
    fn id(self) -> &'static str {
        match self {
            Page::Programs => "page-programs",
            Page::Destinations => "page-destinations",
            Page::New => "page-new",
            Page::Live => "page-live",
            Page::Settings => "page-settings",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Page::Programs => "Programs",
            Page::Destinations => "Destinations",
            Page::New => "New",
            Page::Live => "Live",
            Page::Settings => "Settings",
        }
    }

    /// Whether the page shows the history over the period chosen.
    fn has_period(self) -> bool {
        matches!(self, Page::Programs | Page::Destinations | Page::New)
    }
}

/// How far back the window looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Hour,
    Day,
    Week,
}

impl Period {
    const ALL: [Period; 3] = [Period::Hour, Period::Day, Period::Week];

    fn length(self) -> Duration {
        const HOUR: u64 = 60 * 60;
        Duration::from_secs(match self {
            Period::Hour => HOUR,
            Period::Day => 24 * HOUR,
            Period::Week => 7 * 24 * HOUR,
        })
    }

    /// Its tab's id.
    fn id(self) -> &'static str {
        match self {
            Period::Hour => "period-hour",
            Period::Day => "period-day",
            Period::Week => "period-week",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Period::Hour => "1 hour",
            Period::Day => "24 hours",
            Period::Week => "7 days",
        }
    }

    /// The period in a sentence, after "in" or "over".
    fn phrase(self) -> &'static str {
        match self {
            Period::Hour => "the last hour",
            Period::Day => "the last 24 hours",
            Period::Week => "the last 7 days",
        }
    }
}

/// What the latest read of the history gave.
enum Shown {
    /// The first read hasn't finished.
    Reading,
    /// The collector has never recorded anything.
    NoHistory,
    History(Read),
    /// Why the history couldn't be read.
    Failed(String),
}

pub struct Viewer {
    history: Arc<dyn History>,
    period: Period,
    shown: Shown,
    /// The path of the program whose destinations show. It stays chosen across reads for
    /// as long as the program is in them.
    selected: Option<String>,
    /// The destination whose programs show, likewise.
    selected_destination: Option<String>,
    /// What the lists of programs and destinations are narrowed to.
    search: Entity<InputState>,
    _search_changes: Subscription,
    /// Reads the history now and then again every [`REFRESH`]. Replacing it reads at once.
    refresh: Task<()>,
    setup: Arc<dyn Setup>,
    page: Page,
    /// What is installed, once asked, or why that can't be told.
    components: Option<Result<Components, String>>,
    /// Asks what is installed now and then again every [`SETUP_REFRESH`].
    watch_setup: Task<()>,
    /// The change to what is installed that is under way.
    changing: Option<Task<()>>,
    /// Why the last change failed.
    change_problem: Option<String>,
    live: Rc<dyn Live>,
    /// Whether a collector is serving the live feed.
    live_connected: bool,
    /// What the feed brought in the last [`LIVE_WINDOW`], oldest first.
    recent: Vec<Activity>,
    /// Asks the feed what arrived, every [`LIVE_REFRESH`].
    _watch_live: Task<()>,
    /// The first contacts read so far, each a program and a destination, and when the
    /// history was last read. Nothing until the first read.
    known: Option<(HashSet<(String, String)>, SystemTime)>,
    /// How many first contacts arrived since the New page was last looked at.
    unseen: usize,
    /// Says when a program uses the network for the first time.
    alerts: Option<Rc<dyn Alerts>>,
    /// Tells who made each program.
    identities: Option<Arc<dyn Identities>>,
    /// Who made the programs asked about so far, by their files. One that couldn't be
    /// told is here with nothing, so it isn't asked about again.
    identified: HashMap<String, Option<Identity>>,
    /// The asking under way.
    identifying: Option<Task<()>>,
    /// Blocks programs, and tells which are blocked.
    firewall: Option<Arc<dyn Firewall>>,
    /// The paths of the blocked programs, once read.
    blocked: Vec<String>,
    /// The reading of what is blocked, or the change to it, under way.
    blocking: Option<Task<()>>,
    /// Whether what is under way is a change, which Windows asks about first.
    block_changing: bool,
    /// Why the last change to what is blocked failed.
    block_problem: Option<String>,
    /// The databases that say where destinations are.
    places: Option<Arc<dyn places::Source>>,
    /// What databases there are, once asked.
    places_status: Option<places::Status>,
    /// The asking, or the fetching, under way.
    places_task: Option<Task<()>>,
    /// Whether what is under way is a fetch.
    places_fetching: bool,
    /// Why the last fetch failed.
    places_problem: Option<String>,
}

impl Viewer {
    pub fn new(
        history: Arc<dyn History>,
        setup: Arc<dyn Setup>,
        live: Rc<dyn Live>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let search_changes = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            history,
            period: Period::Day,
            shown: Shown::Reading,
            selected: None,
            selected_destination: None,
            search,
            _search_changes: search_changes,
            refresh: Self::watch(cx),
            setup,
            page: Page::Programs,
            components: None,
            watch_setup: Self::watch_setup(cx),
            changing: None,
            change_problem: None,
            live,
            live_connected: false,
            recent: Vec::new(),
            _watch_live: Self::watch_live(cx),
            known: None,
            unseen: 0,
            alerts: None,
            identities: None,
            identified: HashMap::new(),
            identifying: None,
            firewall: None,
            blocked: Vec::new(),
            blocking: None,
            block_changing: false,
            block_problem: None,
            places: None,
            places_status: None,
            places_task: None,
            places_fetching: false,
            places_problem: None,
        }
    }

    /// Offers to fetch the databases of `places`, if there is anywhere to keep them, and
    /// shows what there is.
    pub fn placing(
        mut self,
        places: Option<Arc<dyn places::Source>>,
        cx: &mut Context<Self>,
    ) -> Self {
        self.places = places;
        self.read_places(false, cx);
        self
    }

    /// Asks what databases there are, after fetching them if `fetch`.
    fn read_places(&mut self, fetch: bool, cx: &mut Context<Self>) {
        let Some(places) = self.places.clone() else {
            return;
        };
        if self.places_fetching {
            return;
        }
        if fetch {
            self.places_problem = None;
            self.places_fetching = true;
        }
        self.places_task = Some(cx.spawn(async move |this, cx| {
            let (fetched, status) = cx
                .background_executor()
                .spawn(async move {
                    let fetched = if fetch { places.fetch() } else { Ok(()) };
                    (fetched, places.status())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.places_task = None;
                this.places_fetching = false;
                if let Err(error) = fetched {
                    this.places_problem = Some(format!("{error:#}"));
                }
                this.places_status = Some(status);
                if fetch {
                    // The history says where destinations are from the next read on.
                    this.refresh = Self::watch(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Offers to block programs through `firewall`, and shows which are blocked.
    pub fn blocking(mut self, firewall: Arc<dyn Firewall>, cx: &mut Context<Self>) -> Self {
        self.firewall = Some(firewall);
        self.read_blocked(None, cx);
        self
    }

    /// Reads what is blocked, after making `change` if there is one: a program's path and
    /// whether to block it. Windows asks for administrator rights before a change.
    fn read_blocked(&mut self, change: Option<(String, bool)>, cx: &mut Context<Self>) {
        let Some(firewall) = self.firewall.clone() else {
            return;
        };
        if self.block_changing {
            return;
        }
        if change.is_some() {
            self.block_problem = None;
            self.block_changing = true;
        }
        self.blocking = Some(cx.spawn(async move |this, cx| {
            let (changed, blocked) = cx
                .background_executor()
                .spawn(async move {
                    let changed = match change {
                        Some((path, blocked)) => firewall.set(&path, blocked),
                        None => Ok(()),
                    };
                    (changed, firewall.blocked())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.blocking = None;
                this.block_changing = false;
                if let Err(error) = changed {
                    this.block_problem = Some(format!("{error:#}"));
                }
                if let Ok(blocked) = blocked {
                    this.blocked = blocked;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Whether the program at `file` is blocked.
    fn is_blocked(&self, file: &str) -> bool {
        self.blocked.iter().any(|path| firewall::same(path, file))
    }

    /// Shows who made each program, as `identities` tells it.
    pub fn identifying(mut self, identities: Arc<dyn Identities>) -> Self {
        self.identities = Some(identities);
        self
    }

    /// Asks who made the programs in a read that haven't been asked about, a batch at a
    /// time, off the window's thread: checking a signature can take a moment.
    fn identify(&mut self, read: &Read, cx: &mut Context<Self>) {
        let Some(identities) = self.identities.clone() else {
            return;
        };
        if self.identifying.is_some() {
            return;
        }
        let mut paths: Vec<String> = Vec::new();
        for program in &read.usage {
            if let Some(file) = crate::format::file(&program.program)
                && !self.identified.contains_key(file)
                && !paths.iter().any(|path| path == file)
                && paths.len() < identity::BATCH
            {
                paths.push(file.to_owned());
            }
        }
        if paths.is_empty() {
            return;
        }
        self.identifying = Some(cx.spawn(async move |this, cx| {
            let asked = paths.clone();
            let found = cx
                .background_executor()
                .spawn(async move { identities.identify(&paths) })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                let mut found = found;
                for path in asked {
                    let identity = found.remove(&path);
                    this.identified.insert(path, identity);
                }
                this.identifying = None;
                // Whatever the batch left out is asked about next.
                if let Shown::History(read) = std::mem::replace(&mut this.shown, Shown::Reading) {
                    this.identify(&read, cx);
                    this.shown = Shown::History(read);
                }
                cx.notify();
            });
        }));
    }

    /// Notifies through `alerts` when a program uses the network for the first time
    /// while the window is open.
    pub fn alerting(mut self, alerts: Rc<dyn Alerts>) -> Self {
        self.alerts = Some(alerts);
        self
    }

    /// Takes note of the first contacts in a read: those that happened since the last
    /// one count as unseen until the New page is looked at, and a program new to the
    /// network is worth a notification.
    fn notice_contacts(&mut self, read: &Read) {
        let now = SystemTime::now();
        let key = |contact: &infernal_store::Contact| {
            (contact.program.clone(), contact.destination.clone())
        };
        let Some((known, last)) = &mut self.known else {
            // What the history held when the window opened is not news.
            self.known = Some((read.contacts.iter().map(key).collect(), now));
            return;
        };
        // A longer period brings older contacts for the first time too; those are not new.
        let recent = *last - CONTACT_DELAY;
        let mut fresh = Vec::new();
        for contact in &read.contacts {
            if known.insert(key(contact)) && contact.at >= recent {
                fresh.push(contact);
            }
        }
        *last = now;
        if self.page != Page::New {
            self.unseen += fresh.len();
        }
        let programs: Vec<&str> = fresh
            .iter()
            .filter(|contact| contact.new_program)
            .map(|contact| crate::format::name(&contact.program))
            .collect();
        if let (Some(alerts), Some(first)) = (&self.alerts, programs.first()) {
            let title = match programs.len() {
                1 => format!("{first} used the network for the first time"),
                count => format!("{count} programs used the network for the first time"),
            };
            let body = match programs.len() {
                1 => fresh
                    .iter()
                    .find(|contact| contact.new_program)
                    .map(|contact| format!("It reached {}.", contact.destination))
                    .unwrap_or_default(),
                _ => programs.join(", "),
            };
            alerts.tell(&title, &body);
        }
    }

    fn watch_live(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.take_live(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(LIVE_REFRESH).await;
            }
        })
    }

    /// Adds what the feed brought and drops what has left the last minute.
    fn take_live(&mut self, cx: &mut Context<Self>) {
        let arrived = self.live.take();
        let oldest = self.live.now() - LIVE_WINDOW;
        let before = self.recent.len();
        self.recent.retain(|activity| activity.at > oldest);
        let changed = before != self.recent.len()
            || !arrived.activity.is_empty()
            || arrived.connected != self.live_connected;
        self.recent.extend(arrived.activity);
        self.live_connected = arrived.connected;
        // The Live page's chart moves with the clock even when nothing arrives.
        if changed || self.page == Page::Live {
            cx.notify();
        }
    }

    fn watch_setup(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(setup) = this.update(cx, |this, _| this.setup.clone()) else {
                    break;
                };
                let components = cx
                    .background_executor()
                    .spawn(async move { setup.components() })
                    .await
                    .map_err(|error| format!("{error:#}"));
                let shown = this.update(cx, |this, cx| {
                    if this.components.as_ref() != Some(&components) {
                        this.components = Some(components);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
                cx.background_executor().timer(SETUP_REFRESH).await;
            }
        })
    }

    /// Makes a change to what is installed, unless one is under way. Windows asks for
    /// administrator rights before anything changes.
    fn change(&mut self, action: Action, component: Option<Component>, cx: &mut Context<Self>) {
        if self.changing.is_some() {
            return;
        }
        // Uninstalling the viewer this window runs from leaves nothing to show.
        let closes = action == Action::Uninstall
            && component != Some(Component::Collector)
            && matches!(&self.components, Some(Ok(components)) if components.installed_copy);
        let setup = self.setup.clone();
        self.change_problem = None;
        self.changing = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { setup.change(action, component) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.changing = None;
                match result {
                    Ok(()) if closes => cx.quit(),
                    Ok(()) => {}
                    Err(error) => this.change_problem = Some(format!("{error:#}")),
                }
                this.watch_setup = Self::watch_setup(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::New {
            self.unseen = 0;
        }
        cx.notify();
    }

    fn watch(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(read) = this.update(cx, |this, cx| this.read(cx)) else {
                    break;
                };
                let result = read.await;
                if this.update(cx, |this, cx| this.show(result, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(REFRESH).await;
            }
        })
    }

    fn read(&self, cx: &mut Context<Self>) -> Task<Result<Option<Read>>> {
        let history = self.history.clone();
        let until = SystemTime::now();
        let since = until - self.period.length();
        cx.background_executor()
            .spawn(async move { history.read(since, until) })
    }

    fn show(&mut self, result: Result<Option<Read>>, cx: &mut Context<Self>) {
        self.shown = match result {
            Ok(Some(read)) => {
                let kept = self
                    .selected
                    .as_ref()
                    .is_some_and(|path| read.usage.iter().any(|program| &program.program == path));
                if !kept {
                    self.selected = read.usage.first().map(|program| program.program.clone());
                }
                self.notice_contacts(&read);
                self.identify(&read, cx);
                Shown::History(read)
            }
            Ok(None) => Shown::NoHistory,
            Err(error) => Shown::Failed(format!("{error:#}")),
        };
        cx.notify();
    }

    fn set_period(&mut self, period: Period, cx: &mut Context<Self>) {
        if self.period != period {
            self.period = period;
            self.refresh = Self::watch(cx);
            cx.notify();
        }
    }

    /// The history as last read, if it could be.
    fn history(&self) -> Option<&Read> {
        match &self.shown {
            Shown::History(read) => Some(read),
            _ => None,
        }
    }

    /// What the search box holds, in lower case, to match names against.
    fn query(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// What a page of the history shows in place of it: nothing yet, that there is none,
    /// or why it can't be read.
    fn history_notice(&self) -> Option<AnyElement> {
        match &self.shown {
            Shown::History(_) => None,
            Shown::Reading => Some(div().into_any_element()),
            Shown::NoHistory => Some(
                notice(
                    IconName::Radar,
                    "No history yet",
                    "Nothing has been recorded on this computer. Settings installs the \
                     collector, which records from then on.",
                )
                .into_any_element(),
            ),
            Shown::Failed(why) => Some(
                notice(
                    IconName::TriangleAlert,
                    "The history can't be read",
                    why.clone(),
                )
                .into_any_element(),
            ),
        }
    }

    /// What a page says when the period holds nothing.
    fn quiet_notice(&self) -> AnyElement {
        notice(
            IconName::Radar,
            "Nothing left this computer",
            format!(
                "No program used the network in {} while the collector was recording.",
                self.period.phrase()
            ),
        )
        .into_any_element()
    }

    /// What stands in for the details when a list has no row to show them for.
    fn nothing_listed(&self, query: &str) -> AnyElement {
        if query.is_empty() {
            return self.quiet_notice();
        }
        notice(
            IconName::Search,
            "Nothing matches",
            format!(
                "No program or destination in {} has \"{query}\" in its name.",
                self.period.phrase()
            ),
        )
        .into_any_element()
    }

    /// The strip under the title bar: the pages, how far back they look, and whether
    /// anything is recording.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut pages = Segmented::new();
        for page in Page::ALL {
            // The New tab counts what arrived since it was last looked at.
            let label = match page {
                Page::New if self.unseen > 0 => format!("New · {}", self.unseen),
                _ => page.label().to_owned(),
            };
            pages = pages.tab(
                page.id(),
                label,
                page == self.page,
                cx.listener(move |this, _, _, cx| this.set_page(page, cx)),
            );
        }
        let periods = self.page.has_period().then(|| {
            let mut periods = Segmented::new();
            for period in Period::ALL {
                periods = periods.tab(
                    period.id(),
                    period.label(),
                    period == self.period,
                    cx.listener(move |this, _, _, cx| this.set_period(period, cx)),
                );
            }
            periods
        });
        let recording = match &self.components {
            // A collector serving the feed is recording, however it was started.
            _ if self.live_connected => Some((theme::SUCCESS, "Recording")),
            Some(Ok(components)) => match components.service {
                ServiceState::Running => Some((theme::SUCCESS, "Recording")),
                ServiceState::Missing => Some((theme::WARNING, "Collector not installed")),
                ServiceState::Stopped => Some((theme::WARNING, "Collector stopped")),
                ServiceState::Starting => Some((theme::INFO, "Collector starting")),
                ServiceState::Stopping => Some((theme::INFO, "Collector stopping")),
                ServiceState::Unknown => None,
            },
            _ => None,
        };
        h_flex()
            .flex_none()
            .h(px(48.))
            .px(px(12.))
            .gap(px(12.))
            .bg(color(theme::SIDEBAR))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .child(pages)
            .child(div().flex_1())
            .children(periods)
            .children(recording.map(|(hex, label)| {
                h_flex()
                    .id("recording")
                    .h(theme::COMPACT)
                    .px(px(10.))
                    .gap(px(7.))
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .hover(|light| light.bg(color(theme::HEADING)))
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_SECONDARY))
                    .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Settings, cx)))
                    .child(div().size(px(7.)).rounded_full().bg(color(hex)))
                    .child(label)
                    .test_support()
            }))
    }

    /// The side list of a page: the search box, what the rows are with how many match,
    /// and the rows.
    fn render_list(
        &self,
        id: &'static str,
        heading: &'static str,
        rows: Vec<ProgramRow>,
    ) -> AnyElement {
        v_flex()
            .w(theme::SIDEBAR_WIDTH)
            .flex_shrink_0()
            .bg(color(theme::SIDEBAR))
            .border_r_1()
            .border_color(color(theme::BORDER))
            .pl(px(12.))
            .pr(px(4.))
            .py(px(12.))
            .gap(px(12.))
            .child(
                div().pr(px(8.)).child(
                    Input::new(&self.search)
                        .prefix(icon(IconName::Search, 14., theme::TEXT_MUTED))
                        .cleanable(true),
                ),
            )
            .child(
                h_flex()
                    .px(px(10.))
                    .pr(px(18.))
                    .justify_between()
                    .text_size(theme::META)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(heading)
                    .child(rows.len().to_string()),
            )
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scrollbar()
                    // The scrollbar gets a gutter of its own instead of covering the rows.
                    .child(v_flex().pr(px(12.)).gap(px(2.)).children(rows)),
            )
            .into_any_element()
    }

    /// A page's title over a line about it.
    fn page_heading(title: impl IntoElement, about: Option<String>) -> impl IntoElement {
        v_flex()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(about.map(|about| {
                div()
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(about)
            }))
    }
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Programs => self.render_programs(cx),
            Page::Destinations => self.render_destinations(cx),
            Page::New => self.render_new(),
            Page::Live => self.render_live(),
            Page::Settings => self.render_settings(cx),
        };
        v_flex()
            .size_full()
            .bg(color(theme::GROUND))
            .text_color(color(theme::TEXT))
            .text_size(theme::BODY)
            .line_height(relative(1.5))
            .child(
                TitleBar::new().child(
                    h_flex()
                        .gap(px(8.))
                        .child(icon(IconName::Activity, 16., theme::ACCENT))
                        .child(
                            div()
                                .text_size(theme::ROW)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Infernal Supervisor"),
                        ),
                ),
            )
            .child(self.render_toolbar(cx))
            .child(div().flex_1().min_h(px(0.)).child(page))
    }
}
