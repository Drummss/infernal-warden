//! The strip under the toolbar that says when something wants updating: the collector or
//! this app when one's live feed is a version the other doesn't read, the app itself
//! when a later version is published, the databases of
//! places once they are older than what DB-IP has published since, and the installed
//! programs when this copy is another version. Each has a button that does it, or leads
//! to where it is done, and can be dismissed until the window is opened again.

use std::time::Duration;

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    assets::IconName,
    component::{
        Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div, px,
};
use infernal_install::Component;
use infernal_net::live::Behind;

use super::{Page, Viewer, upkeep::Update};
use crate::{
    components::icon,
    theme::{self, color},
};

/// How old the databases of places get before the window says so. DB-IP publishes new
/// ones each month.
const STALE: Duration = Duration::from_secs(35 * 24 * 60 * 60);

/// Something that wants updating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Advice {
    /// The collector's live feed is a version this app doesn't read.
    Feed,
    /// A later version is published.
    Update,
    /// The databases of places are old.
    Places,
    /// What is installed is another version than this copy.
    Programs,
}

impl Viewer {
    /// What wants updating and hasn't been dismissed, the first of them, with what to
    /// say about it.
    pub(super) fn advice(&self) -> Option<(Advice, String)> {
        let programs = || {
            let components = self.components.as_ref()?.as_ref().ok()?;
            let installed = Component::ALL
                .into_iter()
                .find(|component| components.offers_update(*component))
                .and_then(|component| components.installed(component))?;
            Some((
                Advice::Programs,
                format!(
                    "Version {} is installed, and this copy is {}. Settings can replace it.",
                    installed.version, components.version
                ),
            ))
        };
        let places = || {
            let age = self.places_status.as_ref()?.fetched?.elapsed().ok()?;
            (age > STALE).then(|| {
                (
                    Advice::Places,
                    format!(
                        "The databases of places are {} days old. DB-IP publishes new ones \
                         each month.",
                        age.as_secs() / (24 * 60 * 60)
                    ),
                )
            })
        };
        let feed = || {
            Some((
                Advice::Feed,
                String::from(match self.live_behind? {
                    Behind::Collector => {
                        "The collector that is running is older than this app, so Live shows \
                         nothing. Settings can replace it."
                    }
                    Behind::Reader => {
                        "The collector that is running is newer than this app, so Live shows \
                         nothing. This app wants updating to match."
                    }
                }),
            ))
        };
        let update = || match &self.update {
            Update::Available(version) => Some((
                Advice::Update,
                format!(
                    "Version {version} is available. This copy is {}.",
                    crate::updates::VERSION
                ),
            )),
            Update::Installing(version) => Some((
                Advice::Update,
                format!("Version {version} is being downloaded and put in place."),
            )),
            _ => None,
        };
        [feed(), update(), programs(), places()]
            .into_iter()
            .flatten()
            .find(|(advice, _)| !self.dismissed.contains(advice))
    }

    /// The strip, on every page but Settings, which says the same in its own cards.
    pub(super) fn render_advice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.page == Page::Settings {
            return None;
        }
        let (advice, text) = self.advice()?;
        let act = match advice {
            Advice::Places => Button::new("advice-act")
                .label(if self.places_fetching {
                    "Downloading…"
                } else {
                    "Download"
                })
                .disabled(self.places_fetching)
                .on_click(cx.listener(|this, _, _, cx| this.read_places(true, cx))),
            Advice::Update => {
                let installing = matches!(self.update, Update::Installing(_));
                Button::new("advice-act")
                    .label(if installing { "Updating…" } else { "Update" })
                    .disabled(installing)
                    .on_click(cx.listener(|this, _, _, cx| this.install_update(cx)))
            }
            Advice::Feed | Advice::Programs => Button::new("advice-act")
                .label("Open Settings")
                .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Settings, cx))),
        };
        Some(
            h_flex()
                .id("advice")
                .flex_none()
                .gap(px(10.))
                .px(px(20.))
                .py(px(8.))
                .bg(color(theme::RAISED))
                .border_b_1()
                .border_color(color(theme::BORDER))
                .text_size(theme::ROW)
                .text_color(color(theme::TEXT_SECONDARY))
                .child(icon(IconName::Info, 14., theme::INFO))
                .child(div().flex_1().min_w(px(0.)).child(text))
                .child(
                    act.small()
                        .primary()
                        .h(theme::COMPACT)
                        .px(px(12.))
                        .text_size(theme::ROW),
                )
                .child(
                    Button::new("advice-dismiss")
                        .label("Dismiss")
                        .small()
                        .h(theme::COMPACT)
                        .px(px(12.))
                        .text_size(theme::ROW)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dismissed.insert(advice);
                            cx.notify();
                        })),
                ),
        )
    }
}
