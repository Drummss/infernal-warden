//! What a page says when it has nothing to list.

use gpui_kit::{
    Div, FontWeight, ParentElement, SharedString, Styled, assets::IconName, component::v_flex, div,
    px,
};

use super::icon;
use crate::theme::{self, color};

/// An icon over a title and a line or two saying why the page is empty and what fills it,
/// in the middle of the space it is given.
pub fn notice(
    glyph: IconName,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .p(px(32.))
        .child(icon(glyph, 28., theme::TEXT_MUTED))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .max_w(px(440.))
                .text_center()
                .text_size(theme::ROW)
                .text_color(color(theme::TEXT_MUTED))
                .child(detail.into()),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::IntoElement as _;

    use super::*;
    use crate::ui_test::Ui;

    #[test]
    fn a_notice_sits_in_the_middle() {
        let mut ui = Ui::new();
        let window = ui.preview(560., 260., |_, _| {
            notice(
                IconName::Radar,
                "No history yet",
                "Start the collector from an administrator terminal, and what it records \
                 shows here.",
            )
            .into_any_element()
        });
        ui.assert_snapshot(window.into(), "notice");
    }
}
