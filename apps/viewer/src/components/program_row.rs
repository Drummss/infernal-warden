//! A program in the sidebar: its name over how much it sent and received.

use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
    assets::IconName,
    component::{h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{OnClick, icon};
use crate::{
    format,
    theme::{self, color},
};

#[derive(IntoElement)]
pub struct ProgramRow {
    id: ElementId,
    name: SharedString,
    sent: u64,
    received: u64,
    selected: bool,
    on_click: Option<OnClick>,
}

impl ProgramRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            sent: 0,
            received: 0,
            selected: false,
            on_click: None,
        }
    }

    /// The bytes it sent and received.
    pub fn traffic(mut self, sent: u64, received: u64) -> Self {
        self.sent = sent;
        self.received = received;
        self
    }

    /// Whether the main area shows this program's destinations.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for ProgramRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let amount = |glyph, bytes| {
            h_flex()
                .gap(px(3.))
                .child(icon(glyph, 12., theme::TEXT_MUTED))
                .child(format::size(bytes))
        };
        v_flex()
            .id(self.id)
            .px(px(10.))
            .py(px(7.))
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .focus_visible(|row| row.shadow(super::focus_ring()))
            // A hover would dim the selected row, so only the others answer to the pointer.
            .when(self.selected, |row| row.bg(color(theme::SELECTED)))
            .when(!self.selected, |row| {
                row.hover(|row| row.bg(color(theme::HEADING)))
            })
            .when_some(self.on_click, |row, handler| row.on_click(handler))
            .child(div().truncate().text_size(theme::ROW).child(self.name))
            .child(
                h_flex()
                    .gap(px(12.))
                    .text_size(theme::META)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(amount(IconName::ArrowUp, self.sent))
                    .child(amount(IconName::ArrowDown, self.received)),
            )
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::ui_test::Ui;

    #[test]
    fn rows_show_traffic_and_selection() {
        let mut ui = Ui::new();
        let window = ui.preview(280., 180., |_, _| {
            v_flex()
                .gap(px(2.))
                .child(
                    ProgramRow::new("first", "firefox.exe")
                        .traffic(49_862_048, 2_148_442_512)
                        .selected(true),
                )
                .child(ProgramRow::new("second", "sync-client.exe").traffic(5_600_000, 720_000))
                .child(
                    ProgramRow::new(
                        "third",
                        "a-program-with-a-name-too-long-for-the-sidebar.exe",
                    )
                    .traffic(12, 0),
                )
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "program_rows");
    }

    #[test]
    fn a_click_runs_the_handler() {
        let clicks = Rc::new(Cell::new(0));
        let counted = clicks.clone();
        let mut ui = Ui::new();
        let window = ui.preview(280., 80., move |_, _| {
            let counted = counted.clone();
            ProgramRow::new("first", "firefox.exe")
                .on_click(move |_, _, _| counted.set(counted.get() + 1))
                .into_any_element()
        });
        ui.window(window.into(), |window, cx| window.click("first", cx));
        assert_eq!(clicks.get(), 1);
    }
}
