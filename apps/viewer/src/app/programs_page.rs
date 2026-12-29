//! The Programs page: each program that used the network over the period, and for the one
//! chosen, when its traffic went and where.

use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    component::{h_flex, scroll::ScrollableElement as _, v_flex},
    div, px,
};
use infernal_store::ProgramUsage;

use super::Viewer;
use crate::{
    components::{DestinationTable, ProgramRow, TrafficChart, card, chart_key, stat},
    format,
    theme::{self, color},
};

impl Viewer {
    pub(super) fn render_programs(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(notice) = self.history_notice() {
            return notice;
        }
        let Some(read) = self.history() else {
            return div().into_any_element();
        };
        let query = self.query(cx);
        let found = || read.usage.iter().filter(|program| matches(program, &query));
        // The one chosen while the search still lists it, or the first one listed.
        let chosen = found()
            .find(|program| Some(&program.program) == self.selected.as_ref())
            .or_else(|| found().next());
        let rows = read
            .usage
            .iter()
            .enumerate()
            .filter(|(_, program)| matches(program, &query))
            .map(|(index, program)| {
                let path = program.program.clone();
                ProgramRow::new(
                    ("program", index),
                    format::name(&program.program).to_owned(),
                )
                .traffic(program.total.sent, program.total.received)
                .selected(chosen.is_some_and(|chosen| chosen.program == program.program))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(path.clone());
                    cx.notify();
                }))
            })
            .collect();
        h_flex()
            .size_full()
            .items_stretch()
            .child(self.render_list("programs", "Programs", rows))
            .child(div().flex_1().min_w(px(0.)).child(match chosen {
                Some(program) => self.render_program(program),
                None => self.nothing_listed(&query),
            }))
            .into_any_element()
    }

    fn render_program(&self, program: &ProgramUsage) -> AnyElement {
        let name = format::name(&program.program).to_owned();
        // A stand-in such as `System` has no path to show under its name.
        let path = (name != program.program).then(|| program.program.clone());
        let identity = format::file(&program.program)
            .and_then(|file| self.identified.get(file)?.as_ref())
            .map(|identity| {
                let shade = if identity.doubtful() {
                    theme::WARNING
                } else {
                    theme::TEXT_MUTED
                };
                div()
                    .text_size(theme::META)
                    .text_color(color(shade))
                    .child(identity.line())
            });
        let figures = h_flex()
            .gap(px(12.))
            .child(stat("Sent", format::size(program.total.sent)))
            .child(stat("Received", format::size(program.total.received)))
            .child(stat("Connections", program.total.connections.to_string()))
            .child(stat("Destinations", program.destinations.len().to_string()));
        let timeline = self
            .history()
            .and_then(|read| read.timelines.get(&program.program))
            .cloned()
            .unwrap_or_default();
        let chart = card()
            .p(px(16.))
            .gap(px(12.))
            .child(
                h_flex()
                    .justify_between()
                    .text_size(theme::META)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(format!("Over {}", self.period.phrase()))
                    .child(chart_key()),
            )
            .child(TrafficChart::new(timeline));
        div()
            .id("details")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p(px(32.))
                    .gap(px(20.))
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .child(Self::page_heading(name, path))
                            .children(identity),
                    )
                    .child(figures)
                    .child(chart)
                    .child(DestinationTable::new(&program.destinations)),
            )
            .into_any_element()
    }
}

/// Whether `query`, in lower case, is in the program's name or one of its destinations'.
fn matches(program: &ProgramUsage, query: &str) -> bool {
    query.is_empty()
        || format::name(&program.program)
            .to_lowercase()
            .contains(query)
        || program
            .destinations
            .iter()
            .any(|(destination, _)| destination.to_lowercase().contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::fixture;

    #[test]
    fn a_search_matches_a_program_s_name_or_its_destinations() {
        let usage = fixture::day();
        let found = |query: &str| -> Vec<&str> {
            usage
                .iter()
                .filter(|program| matches(program, query))
                .map(|program| format::name(&program.program))
                .collect()
        };
        assert_eq!(found("").len(), 3);
        assert_eq!(found("fire"), ["firefox.exe"]);
        assert_eq!(found("storage.example"), ["sync-client.exe"]);
        // The folder a program is in isn't its name.
        assert!(found("mozilla").is_empty());
    }
}
