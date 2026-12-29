//! The Programs page: each program that used the network over the period, and for the one
//! chosen, when its traffic went and where.

use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    component::{
        Disableable as _, Sizable as _, button::Button, h_flex, scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use infernal_store::ProgramUsage;

use super::Viewer;
use crate::{
    components::{DestinationTable, ProgramRow, TrafficChart, card, chart_key, pill, stat},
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
                Some(program) => self.render_program(program, cx),
                None => self.nothing_listed(&query),
            }))
            .into_any_element()
    }

    fn render_program(&self, program: &ProgramUsage, cx: &mut Context<Self>) -> AnyElement {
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
        let places = self
            .history()
            .map(|read| {
                read.places
                    .iter()
                    .map(|(destination, place)| (destination.clone(), place.short()))
                    .collect()
            })
            .unwrap_or_default();
        // A service host shares its file with every other, so blocking one would block
        // them all; a stand-in has no file to block.
        let blockable = format::file(&program.program)
            .filter(|file| *file == program.program && self.firewall.is_some());
        let block = blockable.map(|file| {
            let blocked = self.is_blocked(file);
            let path = file.to_owned();
            h_flex()
                .flex_none()
                .gap(px(10.))
                .when(blocked, |row| {
                    row.child(pill("Blocked").text_color(color(theme::WARNING)))
                })
                .child(
                    Button::new("block")
                        .label(if blocked { "Unblock" } else { "Block" })
                        .small()
                        .h(theme::COMPACT)
                        .px(px(12.))
                        .text_size(theme::ROW)
                        .disabled(self.block_changing)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.read_blocked(Some((path.clone(), !blocked)), cx);
                        })),
                )
        });
        let block_problem = self.block_problem.clone().map(|why| {
            card()
                .id("block-problem")
                .px(px(16.))
                .py(px(12.))
                .border_color(color(theme::DANGER_BORDER))
                .bg(color(theme::DANGER_SURFACE))
                .text_size(theme::ROW)
                .text_color(color(theme::REMOVED))
                .child(why)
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
                        h_flex()
                            .items_start()
                            .justify_between()
                            .gap(px(16.))
                            .child(
                                v_flex()
                                    .min_w(px(0.))
                                    .gap(px(6.))
                                    .child(Self::page_heading(name, path))
                                    .children(identity),
                            )
                            .children(block),
                    )
                    .children(block_problem)
                    .child(figures)
                    .child(chart)
                    .child(DestinationTable::new(&program.destinations).places(places)),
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
