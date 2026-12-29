//! Containers: the card that holds a table, the pill, and the tile for one figure.

use gpui_kit::{Div, FontWeight, ParentElement, SharedString, Styled, component::v_flex, div, px};

use crate::theme::{self, color};

/// A raised box with rounded corners, for a view to fill.
pub fn card() -> Div {
    v_flex()
        .rounded(theme::RADIUS_LG)
        .border_1()
        .border_color(color(theme::BORDER))
        .bg(color(theme::SURFACE))
        .overflow_hidden()
}

/// A small label with an edge, such as a port.
pub fn pill(text: impl Into<SharedString>) -> Div {
    div()
        .flex_shrink_0()
        .h(px(22.))
        .flex()
        .items_center()
        .px(px(8.))
        .rounded(theme::RADIUS_SM)
        .bg(color(theme::BUBBLE))
        .border_1()
        .border_color(color(theme::OUTLINE))
        .text_size(theme::META)
        .text_color(color(theme::TEXT_SECONDARY))
        .child(text.into())
}

/// One figure under what it counts, such as how much a program sent.
pub fn stat(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    card()
        .flex_1()
        .min_w(px(0.))
        .px(px(16.))
        .py(px(12.))
        .gap(px(2.))
        .child(
            div()
                .text_size(theme::META)
                .text_color(color(theme::TEXT_MUTED))
                .child(label.into()),
        )
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(value.into()),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement as _, component::h_flex, px};

    use super::*;
    use crate::ui_test::Ui;

    #[test]
    fn card_and_pills() {
        let mut ui = Ui::new();
        let window = ui.preview(320., 130., |_, _| {
            card()
                .p(px(12.))
                .gap(px(8.))
                .child("A card holds a group of rows.")
                .child(
                    h_flex()
                        .gap(px(6.))
                        .child(pill("tcp 443"))
                        .child(pill("udp 53")),
                )
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "card_and_pills");
    }

    #[test]
    fn figures_share_a_row() {
        let mut ui = Ui::new();
        let window = ui.preview(520., 110., |_, _| {
            h_flex()
                .gap(px(12.))
                .child(stat("Sent", "47.6 MB"))
                .child(stat("Received", "2.0 GB"))
                .child(stat("Connections", "52"))
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "stats");
    }
}
