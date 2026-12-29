//! The table of where a program's traffic went: each destination with its ports, how much
//! went each way, and how many connections were opened.

use std::collections::HashMap;

use gpui_kit::{
    App, Div, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
    component::h_flex, div, prelude::FluentBuilder as _, px,
};
use infernal_store::Totals;

use super::{card, pill};
use crate::{
    format,
    theme::{self, color},
};

/// How many of a destination's ports are listed before the rest are counted.
const PORTS_SHOWN: usize = 2;
/// Room for two five-digit ports and the count of the rest.
const PORTS_WIDTH: Pixels = px(210.);
const AMOUNT_WIDTH: Pixels = px(84.);
const CONNECTIONS_WIDTH: Pixels = px(92.);

const PROGRAM_WIDTH: Pixels = px(190.);

/// The destinations in the order given, which is most sent first from the store.
#[derive(IntoElement)]
pub struct DestinationTable {
    /// Each destination, after the program it belongs to when the table spans programs.
    rows: Vec<(Option<String>, String, Totals)>,
    programs: bool,
    heading: &'static str,
    /// Where each destination is, by its name, for those it is known of.
    places: HashMap<String, String>,
}

impl DestinationTable {
    /// One program's destinations.
    pub fn new(rows: &[(String, Totals)]) -> Self {
        Self {
            rows: rows
                .iter()
                .map(|(destination, totals)| (None, destination.clone(), totals.clone()))
                .collect(),
            programs: false,
            heading: "Destination",
            places: HashMap::new(),
        }
    }

    /// Says after each destination's name where it is, as `places` has it.
    pub fn places(mut self, places: HashMap<String, String>) -> Self {
        self.places = places;
        self
    }

    /// What the rows are called, when they aren't destinations: the programs that reached
    /// one destination, say.
    pub fn heading(mut self, heading: &'static str) -> Self {
        self.heading = heading;
        self
    }

    /// Destinations of several programs, each row led by its program's name.
    pub fn by_program(rows: Vec<(String, String, Totals)>) -> Self {
        Self {
            rows: rows
                .into_iter()
                .map(|(program, destination, totals)| (Some(program), destination, totals))
                .collect(),
            programs: true,
            heading: "Destination",
            places: HashMap::new(),
        }
    }
}

impl RenderOnce for DestinationTable {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let heading = line()
            .h(px(34.))
            .bg(color(theme::HEADING))
            .text_size(theme::META)
            .text_color(color(theme::TEXT_MUTED))
            .when(self.programs, |heading| {
                heading.child(div().w(PROGRAM_WIDTH).flex_shrink_0().child("Program"))
            })
            .child(div().flex_1().child(self.heading))
            .child(div().w(PORTS_WIDTH).flex_shrink_0().child("Ports"))
            .child(number(AMOUNT_WIDTH, "Sent"))
            .child(number(AMOUNT_WIDTH, "Received"))
            .child(number(CONNECTIONS_WIDTH, "Connections"));
        let places = self.places;
        card().child(heading).children(self.rows.into_iter().map(
            |(program, destination, totals)| {
                let place = places.get(&destination).cloned();
                let more = totals.ports.len().saturating_sub(PORTS_SHOWN);
                line()
                    .h(px(40.))
                    .border_t_1()
                    .border_color(color(theme::RULE))
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_ROW))
                    .children(program.map(|program| {
                        div()
                            .w(PROGRAM_WIDTH)
                            .flex_shrink_0()
                            .truncate()
                            .text_color(color(theme::TEXT))
                            .child(program)
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(10.))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_color(color(theme::TEXT))
                                    .child(destination),
                            )
                            // The name keeps its room; where it is takes what is left.
                            .children(place.map(|place| {
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(theme::META)
                                    .text_color(color(theme::TEXT_MUTED))
                                    .child(place)
                            })),
                    )
                    .child(
                        h_flex()
                            .w(PORTS_WIDTH)
                            .flex_shrink_0()
                            .gap(px(4.))
                            .children(
                                totals
                                    .ports
                                    .iter()
                                    .take(PORTS_SHOWN)
                                    .map(|(protocol, port)| pill(format::port(*protocol, *port))),
                            )
                            .when(more > 0, |ports| {
                                ports.child(
                                    div()
                                        .text_size(theme::META)
                                        .text_color(color(theme::TEXT_MUTED))
                                        .child(format!("{more} more")),
                                )
                            }),
                    )
                    .child(number(AMOUNT_WIDTH, format::size(totals.sent)))
                    .child(number(AMOUNT_WIDTH, format::size(totals.received)))
                    .child(number(CONNECTIONS_WIDTH, totals.connections.to_string()))
            },
        ))
    }
}

/// A row of the table, before its cells.
fn line() -> Div {
    h_flex().px(px(14.)).gap(px(12.))
}

/// A cell `width` wide with `text` against its right edge, so figures line up.
fn number(width: Pixels, text: impl Into<SharedString>) -> Div {
    h_flex()
        .w(width)
        .flex_shrink_0()
        .justify_end()
        .child(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{history::fixture, ui_test::Ui};

    #[test]
    fn destinations_line_up_under_their_headings() {
        let mut ui = Ui::new();
        let window = ui.preview(860., 240., |_, _| {
            let usage = fixture::day();
            DestinationTable::new(&usage[0].destinations).into_any_element()
        });
        ui.assert_snapshot(window.into(), "destinations");
    }

    #[test]
    fn a_table_across_programs_leads_with_the_program() {
        let mut ui = Ui::new();
        let window = ui.preview(900., 170., |_, _| {
            DestinationTable::by_program(vec![
                (
                    String::from("firefox.exe"),
                    String::from("video.example.com"),
                    fixture::totals(900_000, 32_000_000, 2, &[443]),
                ),
                (
                    String::from("sync-client.exe"),
                    String::from("storage.example.com"),
                    fixture::totals(3_740_000, 68_000, 1, &[443]),
                ),
            ])
            .into_any_element()
        });
        ui.assert_snapshot(window.into(), "destinations_by_program");
    }

    #[test]
    fn a_long_name_is_cut_short_before_the_ports() {
        let mut ui = Ui::new();
        let window = ui.preview(700., 120., |_, _| {
            DestinationTable::new(&[(
                String::from(
                    "a-very-long-host-name.with-many-labels.cdn.region-1.example-content.com",
                ),
                fixture::totals(1024, 2048, 2, &[443, 8443]),
            )])
            .into_any_element()
        });
        ui.assert_snapshot(window.into(), "destinations_long_name");
    }
}
