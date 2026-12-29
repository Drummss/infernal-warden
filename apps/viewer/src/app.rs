//! The window: the programs that used the network over a period down the side, and where
//! the chosen one's traffic went beside them.
//!
//! The history is read again every few seconds, off the window's thread, so what the
//! collector records while the window is open shows without asking.

mod live_page;
mod settings_page;
#[cfg(test)]
pub(crate) mod tests;

use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement as _, Styled, Task, TestSupportExt as _, Window,
    assets::IconName,
    component::{TitleBar, h_flex, scroll::ScrollableElement, v_flex},
    div, px, relative,
};
use infernal_install::{Component, ServiceState, setup::Action};
use infernal_net::live::Activity;
use infernal_store::ProgramUsage;

use crate::{
    components::{DestinationTable, ProgramRow, Segmented, icon, notice, stat},
    format,
    history::History,
    live::Live,
    setup::{Components, Setup},
    theme::{self, color},
};

/// How often the history is read again.
const REFRESH: Duration = Duration::from_secs(5);

/// How often what is installed, and how the service is doing, is asked again.
const SETUP_REFRESH: Duration = Duration::from_secs(3);

/// How often the live feed is asked what arrived.
const LIVE_REFRESH: Duration = Duration::from_millis(500);
/// How far back the Live page looks.
const LIVE_WINDOW: Duration = Duration::from_secs(60);

/// What the window shows under its toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Programs,
    Live,
    Settings,
}

impl Page {
    const ALL: [Page; 3] = [Page::Programs, Page::Live, Page::Settings];

    /// Its tab's id.
    fn id(self) -> &'static str {
        match self {
            Page::Programs => "page-programs",
            Page::Live => "page-live",
            Page::Settings => "page-settings",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Page::Programs => "Programs",
            Page::Live => "Live",
            Page::Settings => "Settings",
        }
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

    /// The period in a sentence, after "in".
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
    Usage(Vec<ProgramUsage>),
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
}

impl Viewer {
    pub fn new(
        history: Arc<dyn History>,
        setup: Arc<dyn Setup>,
        live: Rc<dyn Live>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            history,
            period: Period::Day,
            shown: Shown::Reading,
            selected: None,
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
        cx.notify();
    }

    /// The strip under the title bar: the pages, and whether anything is recording.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut pages = Segmented::new();
        for page in Page::ALL {
            pages = pages.tab(
                page.id(),
                page.label(),
                page == self.page,
                cx.listener(move |this, _, _, cx| this.set_page(page, cx)),
            );
        }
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

    fn read(&self, cx: &mut Context<Self>) -> Task<Result<Option<Vec<ProgramUsage>>>> {
        let history = self.history.clone();
        let since = SystemTime::now() - self.period.length();
        cx.background_executor()
            .spawn(async move { history.report(since) })
    }

    fn show(&mut self, result: Result<Option<Vec<ProgramUsage>>>, cx: &mut Context<Self>) {
        self.shown = match result {
            Ok(Some(usage)) => {
                let kept = self
                    .selected
                    .as_ref()
                    .is_some_and(|path| usage.iter().any(|program| &program.program == path));
                if !kept {
                    self.selected = usage.first().map(|program| program.program.clone());
                }
                Shown::Usage(usage)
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

    fn select(&mut self, program: String, cx: &mut Context<Self>) {
        self.selected = Some(program);
        cx.notify();
    }

    fn usage(&self) -> &[ProgramUsage] {
        match &self.shown {
            Shown::Usage(usage) => usage,
            _ => &[],
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut periods = Segmented::new().fill();
        for period in Period::ALL {
            periods = periods.tab(
                period.id(),
                period.label(),
                period == self.period,
                cx.listener(move |this, _, _, cx| this.set_period(period, cx)),
            );
        }
        let usage = self.usage();
        let rows = usage.iter().enumerate().map(|(index, program)| {
            let path = program.program.clone();
            ProgramRow::new(
                ("program", index),
                format::name(&program.program).to_owned(),
            )
            .traffic(program.total.sent, program.total.received)
            .selected(self.selected.as_ref() == Some(&program.program))
            .on_click(cx.listener(move |this, _, _, cx| this.select(path.clone(), cx)))
        });
        v_flex()
            .w(theme::SIDEBAR_WIDTH)
            .flex_shrink_0()
            .bg(color(theme::SIDEBAR))
            .border_r_1()
            .border_color(color(theme::BORDER))
            .pl(px(12.))
            .pr(px(4.))
            .py(px(12.))
            .gap(px(14.))
            .child(div().pr(px(8.)).child(periods))
            .child(
                h_flex()
                    .px(px(10.))
                    .pr(px(18.))
                    .justify_between()
                    .text_size(theme::META)
                    .text_color(color(theme::TEXT_MUTED))
                    .child("Programs")
                    .child(usage.len().to_string()),
            )
            .child(
                div()
                    .id("programs")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scrollbar()
                    // The scrollbar gets a gutter of its own instead of covering the rows.
                    .child(v_flex().pr(px(12.)).gap(px(2.)).children(rows)),
            )
    }

    fn render_main(&self) -> AnyElement {
        match &self.shown {
            Shown::Reading => div().into_any_element(),
            Shown::NoHistory => notice(
                IconName::Radar,
                "No history yet",
                "Start the collector from an administrator terminal with \
                 `supervisor-collector record`, and what it records shows here.",
            )
            .into_any_element(),
            Shown::Failed(why) => notice(
                IconName::TriangleAlert,
                "The history can't be read",
                why.clone(),
            )
            .into_any_element(),
            Shown::Usage(usage) => {
                let chosen = usage
                    .iter()
                    .find(|program| Some(&program.program) == self.selected.as_ref());
                match chosen {
                    Some(program) => self.render_program(program),
                    None => notice(
                        IconName::Radar,
                        "Nothing left this computer",
                        format!(
                            "No program used the network in {} while the collector was \
                             recording.",
                            self.period.phrase()
                        ),
                    )
                    .into_any_element(),
                }
            }
        }
    }

    fn render_program(&self, program: &ProgramUsage) -> AnyElement {
        let name = format::name(&program.program).to_owned();
        let header = v_flex()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.clone()),
            )
            // A stand-in such as `System` has no path to show under its name.
            .children((name != program.program).then(|| {
                div()
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(program.program.clone())
            }));
        let figures = h_flex()
            .gap(px(12.))
            .child(stat("Sent", format::size(program.total.sent)))
            .child(stat("Received", format::size(program.total.received)))
            .child(stat("Connections", program.total.connections.to_string()))
            .child(stat("Destinations", program.destinations.len().to_string()));
        div()
            .id("details")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p(px(32.))
                    .gap(px(20.))
                    .child(header)
                    .child(figures)
                    .child(DestinationTable::new(&program.destinations)),
            )
            .into_any_element()
    }
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(match self.page {
                Page::Programs => h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .items_stretch()
                    .child(self.render_sidebar(cx))
                    .child(div().flex_1().min_w(px(0.)).child(self.render_main()))
                    .into_any_element(),
                Page::Live => div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_live())
                    .into_any_element(),
                Page::Settings => div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_settings(cx))
                    .into_any_element(),
            })
    }
}
