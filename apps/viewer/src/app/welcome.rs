//! What a first run shows in place of empty pages: what the app is, and the ways to
//! begin.

use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, Styled as _,
    assets::IconName,
    component::{
        Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div, px,
};
use infernal_install::setup::Action;

use super::Viewer;
use crate::{
    components::{card, icon},
    theme::{self, color},
};

impl Viewer {
    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.changing.is_some() || self.record_task.is_some();
        let has_source = matches!(&self.components, Some(Ok(components)) if components.has_source);
        let button = |id: &'static str, label: &'static str| {
            Button::new(id)
                .label(label)
                .small()
                .h(theme::COMPACT)
                .px(px(14.))
                .text_size(theme::ROW)
                .disabled(busy)
        };
        let way = |title: &'static str, about: &'static str, act: Button| {
            h_flex()
                .gap(px(16.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(
                            div()
                                .text_size(theme::ROW)
                                .text_color(color(theme::TEXT_MUTED))
                                .child(about),
                        ),
                )
                .child(act)
        };
        let install = has_source.then(|| {
            way(
                "Install it",
                "The collector records from the moment Windows starts, whoever is signed \
                 in, from a folder other programs can't change. This is the safer way to \
                 run it.",
                button("welcome-install", "Install")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.welcomed(cx);
                        this.change(Action::Install, None, cx);
                    })),
            )
        });
        let record = self.recorder.is_some().then(|| {
            way(
                "Record without installing",
                "Windows asks for permission each time, and recording stops when the app \
                 quits. Nothing is added to the computer but the history.",
                button("welcome-record", "Start recording").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.welcomed(cx);
                        this.record(true, cx);
                    },
                )),
            )
        });
        let later = way(
            "Look around first",
            "Settings can do either later.",
            button("welcome-later", "Not now")
                .on_click(cx.listener(|this, _, _, cx| this.welcomed(cx))),
        );
        let checks = self.checks_updates();
        let updates = self.updates.is_some().then(|| {
            way(
                "Check for updates automatically",
                "Off, the app never uses the network unless asked. On, it looks for a \
                 later version when it starts and once a day, which tells GitHub only \
                 this computer's address.",
                button("welcome-updates", if checks { "On" } else { "Off" })
                    .when_checked(checks)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_checks_updates(!checks, cx);
                    })),
            )
        });
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w(px(620.))
                    .gap(px(20.))
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .child(icon(IconName::Activity, 28., theme::ACCENT))
                            .child(
                                div()
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Welcome to Infernal Warden"),
                            )
                            .child(
                                div()
                                    .text_size(theme::ROW)
                                    .text_color(color(theme::TEXT_SECONDARY))
                                    .child(
                                        "It shows which programs on this computer use the \
                                         network, and where their traffic goes. Nothing is \
                                         recorded yet.",
                                    ),
                            ),
                    )
                    .child(
                        card()
                            .p(px(18.))
                            .gap(px(16.))
                            .children(install)
                            .children(record)
                            .child(later),
                    )
                    .children(updates.map(|updates| card().p(px(18.)).child(updates))),
            )
            .into_any_element()
    }
}

/// Marks a button that shows something is on.
trait Checked {
    fn when_checked(self, checked: bool) -> Self;
}

impl Checked for Button {
    fn when_checked(self, checked: bool) -> Self {
        if checked { self.primary() } else { self }
    }
}
