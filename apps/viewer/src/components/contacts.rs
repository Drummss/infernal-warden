//! The list of first contacts: when each program first reached each destination.

use gpui_kit::{
    App, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
    component::h_flex, div, prelude::FluentBuilder as _, px,
};

use super::{card, pill};
use crate::theme::{self, color};

const WHEN_WIDTH: Pixels = px(96.);
const PROGRAM_WIDTH: Pixels = px(220.);

/// One first contact.
pub struct ContactRow {
    /// How long ago, in words.
    pub when: SharedString,
    pub program: SharedString,
    pub destination: SharedString,
    /// Whether it was also the first time the program used the network.
    pub new_program: bool,
}

/// The contacts in the order given, which is newest first from the store.
#[derive(IntoElement)]
pub struct ContactTable {
    rows: Vec<ContactRow>,
}

impl ContactTable {
    pub fn new(rows: Vec<ContactRow>) -> Self {
        Self { rows }
    }
}

impl RenderOnce for ContactTable {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let line = || h_flex().px(px(14.)).gap(px(12.));
        let heading = line()
            .h(px(34.))
            .bg(color(theme::HEADING))
            .text_size(theme::META)
            .text_color(color(theme::TEXT_MUTED))
            .child(div().w(WHEN_WIDTH).flex_shrink_0().child("First seen"))
            .child(div().w(PROGRAM_WIDTH).flex_shrink_0().child("Program"))
            .child(div().flex_1().child("Destination"));
        card()
            .child(heading)
            .children(self.rows.into_iter().map(|row| {
                line()
                    .h(px(40.))
                    .border_t_1()
                    .border_color(color(theme::RULE))
                    .text_size(theme::ROW)
                    .child(
                        div()
                            .w(WHEN_WIDTH)
                            .flex_shrink_0()
                            .text_color(color(theme::TEXT_MUTED))
                            .child(row.when),
                    )
                    .child(
                        div()
                            .w(PROGRAM_WIDTH)
                            .flex_shrink_0()
                            .truncate()
                            .child(row.program),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_color(color(theme::TEXT_ROW))
                            .child(row.destination),
                    )
                    .when(row.new_program, |line| line.child(pill("New program")))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_test::Ui;

    #[test]
    fn contacts_line_up_and_mark_a_new_program() {
        let mut ui = Ui::new();
        let window = ui.preview(760., 190., |_, _| {
            ContactTable::new(vec![
                ContactRow {
                    when: "5 min ago".into(),
                    program: "firefox.exe".into(),
                    destination: "cdn.example.net".into(),
                    new_program: false,
                },
                ContactRow {
                    when: "3 h ago".into(),
                    program: "a-newly-installed-program-with-a-long-name.exe".into(),
                    destination: "updates.example.com".into(),
                    new_program: true,
                },
            ])
            .into_any_element()
        });
        ui.assert_snapshot(window.into(), "contacts");
    }
}
