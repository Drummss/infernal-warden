//! Tabs drawn as one segmented control, such as the window's pages or the choice of how
//! far back to look, with the one shown raised.

use gpui_kit::{
    App, ClickEvent, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, component::h_flex, div,
    prelude::FluentBuilder as _, px,
};

use super::OnClick;
use crate::theme::{self, color};

/// The tabs, each with its id, label, whether it is the one shown, and what a click does.
#[derive(IntoElement, Default)]
pub struct Segmented {
    tabs: Vec<(SharedString, SharedString, bool, OnClick)>,
    fill: bool,
}

impl Segmented {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tab(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        selected: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.tabs
            .push((id.into(), label.into(), selected, Box::new(on_click)));
        self
    }

    /// Takes the width it is given, shared equally between the tabs.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let fill = self.fill;
        h_flex()
            .when(fill, |bar| bar.w_full())
            .when(!fill, |bar| bar.flex_none())
            .gap(px(2.))
            .p(px(2.))
            .rounded(theme::RADIUS)
            // A sunken track with no outline, so it doesn't draw a second box under the
            // title bar.
            .bg(color(theme::SUNKEN))
            .text_size(theme::ROW)
            .children(
                self.tabs
                    .into_iter()
                    .map(|(id, label, selected, on_click)| {
                        div()
                            .id(id)
                            .h(px(28.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(fill, |tab| tab.flex_1())
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(|tab| tab.shadow(super::focus_ring()))
                            .when(selected, |tab| {
                                tab.bg(color(theme::SELECTED))
                                    .text_color(color(theme::TEXT))
                            })
                            .when(!selected, |tab| {
                                tab.text_color(color(theme::TEXT_MUTED))
                                    .hover(|tab| tab.text_color(color(theme::TEXT)))
                            })
                            .on_click(on_click)
                            .child(label)
                            .test_support()
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::ui_test::Ui;

    #[test]
    fn tabs_share_the_width() {
        let mut ui = Ui::new();
        let window = ui.preview(280., 60., |_, _| {
            Segmented::new()
                .fill()
                .tab("hour", "1 hour", false, |_, _, _| {})
                .tab("day", "24 hours", true, |_, _, _| {})
                .tab("week", "7 days", false, |_, _, _| {})
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "segmented");
    }

    #[test]
    fn tabs_take_only_the_room_they_need_unless_told_to_fill() {
        let mut ui = Ui::new();
        let window = ui.preview(420., 60., |_, _| {
            h_flex()
                .child(
                    Segmented::new()
                        .tab("programs", "Programs", true, |_, _, _| {})
                        .tab("settings", "Settings", false, |_, _, _| {}),
                )
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "segmented_pages");
    }

    #[test]
    fn a_click_runs_the_tab_s_handler() {
        let clicks = Rc::new(Cell::new(0));
        let counted = clicks.clone();
        let mut ui = Ui::new();
        let window = ui.preview(280., 60., move |_, _| {
            let counted = counted.clone();
            Segmented::new()
                .tab("hour", "1 hour", true, |_, _, _| {})
                .tab("day", "24 hours", false, move |_, _, _| {
                    counted.set(counted.get() + 1);
                })
                .into_any_element()
        });
        ui.window(window.into(), |window, cx| window.click("day", cx));
        assert_eq!(clicks.get(), 1);
    }
}
