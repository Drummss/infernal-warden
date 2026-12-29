//! The Destinations page: the history from the other side. Each destination anything
//! reached over the period, and for the one chosen, which programs reached it.

use std::collections::BTreeMap;

use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    component::{h_flex, scroll::ScrollableElement as _, v_flex},
    div, px,
};
use infernal_places::Place;
use infernal_store::{ProgramUsage, Totals};

use super::Viewer;
use crate::{
    components::{DestinationTable, ProgramRow, stat},
    format,
};

/// What every program exchanged with one destination.
#[derive(Debug, PartialEq, Eq)]
struct DestinationUsage {
    name: String,
    total: Totals,
    /// Each program's path and what it exchanged, most sent first.
    programs: Vec<(String, Totals)>,
    /// Where it is, with the country's name, if that is known.
    place: Option<String>,
}

impl Viewer {
    pub(super) fn render_destinations(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(notice) = self.history_notice() {
            return notice;
        }
        let Some(read) = self.history() else {
            return div().into_any_element();
        };
        let mut all = by_destination(&read.usage);
        for destination in &mut all {
            destination.place = read.places.get(&destination.name).map(Place::long);
        }
        let query = self.query(cx);
        let found = || {
            all.iter()
                .filter(|destination| matches(destination, &query))
        };
        // The one chosen while the search still lists it, or the busiest one listed.
        let chosen = found()
            .find(|destination| Some(&destination.name) == self.selected_destination.as_ref())
            .or_else(|| found().next());
        let rows = all
            .iter()
            .enumerate()
            .filter(|(_, destination)| matches(destination, &query))
            .map(|(index, destination)| {
                let name = destination.name.clone();
                ProgramRow::new(("destination", index), destination.name.clone())
                    .traffic(destination.total.sent, destination.total.received)
                    .selected(chosen.is_some_and(|chosen| chosen.name == destination.name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_destination = Some(name.clone());
                        cx.notify();
                    }))
            })
            .collect();
        h_flex()
            .size_full()
            .items_stretch()
            .child(self.render_list("destinations", "Destinations", rows))
            .child(div().flex_1().min_w(px(0.)).child(match chosen {
                Some(destination) => render_destination(destination),
                None => self.nothing_listed(&query),
            }))
            .into_any_element()
    }
}

fn render_destination(destination: &DestinationUsage) -> AnyElement {
    let figures = h_flex()
        .gap(px(12.))
        .child(stat("Sent", format::size(destination.total.sent)))
        .child(stat("Received", format::size(destination.total.received)))
        .child(stat(
            "Connections",
            destination.total.connections.to_string(),
        ))
        .child(stat("Programs", destination.programs.len().to_string()));
    let programs: Vec<_> = destination
        .programs
        .iter()
        .map(|(path, totals)| (format::name(path).to_owned(), totals.clone()))
        .collect();
    div()
        .id("details")
        .size_full()
        .overflow_y_scrollbar()
        .child(
            v_flex()
                .p(px(32.))
                .gap(px(20.))
                .child(Viewer::page_heading(
                    destination.name.clone(),
                    destination.place.clone(),
                ))
                .child(figures)
                .child(DestinationTable::new(&programs).heading("Program")),
        )
        .into_any_element()
}

/// The destinations in `usage`, most sent to first.
fn by_destination(usage: &[ProgramUsage]) -> Vec<DestinationUsage> {
    let mut found: BTreeMap<&str, Vec<(String, Totals)>> = BTreeMap::new();
    for program in usage {
        for (destination, totals) in &program.destinations {
            found
                .entry(destination)
                .or_default()
                .push((program.program.clone(), totals.clone()));
        }
    }
    let mut all: Vec<DestinationUsage> = found
        .into_iter()
        .map(|(name, mut programs)| {
            let mut total = Totals::default();
            for (_, each) in &programs {
                total.sent += each.sent;
                total.received += each.received;
                total.connections += each.connections;
                total.ports.extend(&each.ports);
            }
            programs.sort_by(|a, b| b.1.sent.cmp(&a.1.sent).then(a.0.cmp(&b.0)));
            DestinationUsage {
                name: name.to_owned(),
                total,
                programs,
                place: None,
            }
        })
        .collect();
    all.sort_by(|a, b| b.total.sent.cmp(&a.total.sent).then(a.name.cmp(&b.name)));
    all
}

/// Whether `query`, in lower case, is in the destination's name, in where it is, or in the
/// name of a program that reached it.
fn matches(destination: &DestinationUsage, query: &str) -> bool {
    query.is_empty()
        || destination.name.to_lowercase().contains(query)
        || destination
            .place
            .as_ref()
            .is_some_and(|place| place.to_lowercase().contains(query))
        || destination
            .programs
            .iter()
            .any(|(path, _)| format::name(path).to_lowercase().contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::fixture::{program, totals};

    fn usage() -> Vec<ProgramUsage> {
        vec![
            program(
                r"C:\Apps\browser.exe",
                &[
                    ("shared.example.com", totals(100, 10, 1, &[443])),
                    ("only-browser.example.com", totals(500, 0, 2, &[443])),
                ],
            ),
            program(
                r"C:\Apps\updater.exe",
                &[("shared.example.com", totals(900, 5, 1, &[80]))],
            ),
        ]
    }

    #[test]
    fn a_destination_adds_up_every_program_that_reached_it() {
        let all = by_destination(&usage());
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "shared.example.com");
        assert_eq!(all[0].total.sent, 1000);
        assert_eq!(all[0].total.received, 15);
        assert_eq!(all[0].total.ports.len(), 2);
        let programs: Vec<_> = all[0]
            .programs
            .iter()
            .map(|(path, _)| path.as_str())
            .collect();
        assert_eq!(programs, [r"C:\Apps\updater.exe", r"C:\Apps\browser.exe"]);
        assert_eq!(all[1].name, "only-browser.example.com");
    }

    #[test]
    fn a_search_matches_a_destination_or_a_program_that_reached_it() {
        let all = by_destination(&usage());
        let found = |query: &str| -> Vec<&str> {
            all.iter()
                .filter(|destination| matches(destination, query))
                .map(|destination| destination.name.as_str())
                .collect()
        };
        assert_eq!(found("only"), ["only-browser.example.com"]);
        assert_eq!(found("updater"), ["shared.example.com"]);
        assert_eq!(found("browser").len(), 2);
    }
}
