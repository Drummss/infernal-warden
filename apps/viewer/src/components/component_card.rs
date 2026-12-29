//! A part of the supervisor on the Settings page: what it is, whether it is installed and
//! running, where, and the buttons that change that.

use gpui_kit::{
    App, ClickEvent, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
    assets::IconName,
    component::{
        Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{OnClick, card, icon};
use crate::theme::{self, color};

/// How wide the labels of a card's details are, so their values line up.
const LABEL_WIDTH: f32 = 96.;

struct ActionButton {
    id: SharedString,
    label: SharedString,
    primary: bool,
    on_click: OnClick,
}

#[derive(IntoElement)]
pub struct ComponentCard {
    glyph: IconName,
    title: SharedString,
    about: SharedString,
    status: Option<(u32, SharedString)>,
    details: Vec<(SharedString, SharedString)>,
    actions: Vec<ActionButton>,
    busy: bool,
    note: Option<SharedString>,
}

impl ComponentCard {
    pub fn new(
        glyph: IconName,
        title: impl Into<SharedString>,
        about: impl Into<SharedString>,
    ) -> Self {
        Self {
            glyph,
            title: title.into(),
            about: about.into(),
            status: None,
            details: Vec::new(),
            actions: Vec::new(),
            busy: false,
            note: None,
        }
    }

    /// How it is doing, beside a light in the colour `hex`.
    pub fn status(mut self, hex: u32, label: impl Into<SharedString>) -> Self {
        self.status = Some((hex, label.into()));
        self
    }

    /// A labelled fact, such as where it is installed.
    pub fn detail(
        mut self,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        self.details.push((label.into(), value.into()));
        self
    }

    /// A button; the one that is `primary` is what the card suggests doing.
    pub fn action(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        primary: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.actions.push(ActionButton {
            id: id.into(),
            label: label.into(),
            primary,
            on_click: Box::new(on_click),
        });
        self
    }

    /// Whether a change is under way, during which no button can be pressed.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// A line under the details, such as why there is nothing to install from.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
}

impl RenderOnce for ComponentCard {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let busy = self.busy;
        let heading = h_flex()
            .gap(px(12.))
            .child(
                div()
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS)
                    .bg(color(theme::RAISED))
                    .border_1()
                    .border_color(color(theme::BORDER))
                    .child(icon(self.glyph, 16., theme::TEXT_MUTED)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title))
                    .child(
                        div()
                            .text_size(theme::META)
                            .text_color(color(theme::TEXT_MUTED))
                            .child(self.about),
                    ),
            )
            .children(self.status.map(|(hex, label)| {
                h_flex()
                    .flex_none()
                    .gap(px(6.))
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_SECONDARY))
                    .child(div().size(px(7.)).rounded_full().bg(color(hex)))
                    .child(label)
            }));
        let details = v_flex()
            .gap(px(4.))
            .text_size(theme::ROW)
            .children(self.details.into_iter().map(|(label, value)| {
                h_flex()
                    .items_start()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(LABEL_WIDTH))
                            .flex_none()
                            .text_color(color(theme::TEXT_MUTED))
                            .child(label),
                    )
                    .child(div().flex_1().min_w(px(0.)).child(value))
            }))
            .children(self.note.map(|note| {
                div()
                    .pt(px(2.))
                    .text_size(theme::META)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(note)
            }));
        let footer = !self.actions.is_empty();
        let actions = h_flex()
            .gap(px(8.))
            .children(self.actions.into_iter().map(|action| {
                Button::new(gpui_kit::ElementId::Name(action.id))
                    .label(action.label)
                    .small()
                    .h(theme::COMPACT)
                    .px(px(12.))
                    .text_size(theme::ROW)
                    .when(action.primary, |button| button.primary())
                    .disabled(busy)
                    .on_click(action.on_click)
            }));
        card()
            .child(
                v_flex()
                    .p(px(16.))
                    .gap(px(14.))
                    .child(heading)
                    .child(details),
            )
            .when(footer, |card| {
                card.child(
                    div()
                        .px(px(16.))
                        .py(px(12.))
                        .border_t_1()
                        .border_color(color(theme::RULE))
                        .bg(color(theme::HEADING))
                        .child(actions),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::ui_test::Ui;

    fn running() -> ComponentCard {
        ComponentCard::new(
            IconName::Radar,
            "Collector",
            "The service that records network activity from the moment Windows starts.",
        )
        .status(theme::SUCCESS, "Running")
        .detail(
            "Installed at",
            r"C:\Program Files\Infernal Supervisor\supervisor-collector.exe",
        )
        .detail("Version", "0.2.0")
    }

    #[test]
    fn a_running_component_offers_to_stop_and_uninstall() {
        let mut ui = Ui::new();
        let window = ui.preview(680., 250., |_, _| {
            running()
                .action("stop", "Stop", false, |_, _, _| {})
                .action("uninstall", "Uninstall", false, |_, _, _| {})
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "component_running");
    }

    #[test]
    fn a_missing_component_suggests_installing() {
        let mut ui = Ui::new();
        let window = ui.preview(680., 250., |_, _| {
            ComponentCard::new(IconName::Radar, "Collector", "The service that records.")
                .status(theme::IDLE, "Not installed")
                .detail("Would install", r"C:\Program Files\Infernal Supervisor")
                .note("Windows asks for administrator rights first.")
                .action("install", "Install", true, |_, _, _| {})
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "component_missing");
    }

    #[test]
    fn a_click_runs_the_action_unless_a_change_is_under_way() {
        let clicks = Rc::new(Cell::new(0));
        for (busy, expected) in [(false, 1), (true, 1)] {
            let counted = clicks.clone();
            let mut ui = Ui::new();
            let window = ui.preview(680., 250., move |_, _| {
                let counted = counted.clone();
                running()
                    .busy(busy)
                    .action("stop", "Stop", false, move |_, _, _| {
                        counted.set(counted.get() + 1);
                    })
                    .into_any_element()
            });
            ui.window(window.into(), |window, cx| window.click("stop", cx));
            assert_eq!(clicks.get(), expected);
        }
    }
}
