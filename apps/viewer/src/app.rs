//! The window: the programs that used the network over a period down the side, and where
//! the chosen one's traffic went beside them.
//!
//! The history is read again every few seconds, off the window's thread, so what the
//! collector records while the window is open shows without asking.

#[cfg(test)]
mod tests;

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    Styled, Task, Window,
    assets::IconName,
    component::{TitleBar, h_flex, scroll::ScrollableElement, v_flex},
    div, px, relative,
};
use infernal_store::ProgramUsage;

use crate::{
    components::{DestinationTable, ProgramRow, Segmented, icon, notice, stat},
    format,
    history::History,
    theme::{self, color},
};

/// How often the history is read again.
const REFRESH: Duration = Duration::from_secs(5);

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
}

impl Viewer {
    pub fn new(history: Arc<dyn History>, cx: &mut Context<Self>) -> Self {
        Self {
            history,
            period: Period::Day,
            shown: Shown::Reading,
            selected: None,
            refresh: Self::watch(cx),
        }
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
        let mut periods = Segmented::new();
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
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .items_stretch()
                    .child(self.render_sidebar(cx))
                    .child(div().flex_1().min_w(px(0.)).child(self.render_main())),
            )
    }
}
