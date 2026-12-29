//! The Settings page: whether Infernal Warden is installed and where, with one button
//! that installs, replaces or removes both of its programs; then each program by itself,
//! with whether the service is running and a button that repairs it.

#[cfg(test)]
mod tests;

use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _,
    assets::IconName,
    component::{scroll::ScrollableElement as _, v_flex},
    div, px,
};
use infernal_install::{Component, ServiceState, setup::Action};

use super::Viewer;
use crate::{
    components::{ComponentCard, card, notice},
    format,
    setup::Components,
    theme::{self, color},
};

/// How wide the page's column is.
const COLUMN_WIDTH: f32 = 760.;

impl Viewer {
    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let components = match &self.components {
            None => return div().into_any_element(),
            Some(Err(why)) => {
                return notice(
                    IconName::TriangleAlert,
                    "What is installed can't be told",
                    why.clone(),
                )
                .into_any_element();
            }
            Some(Ok(components)) => components,
        };
        let busy = self.changing.is_some();
        let heading = v_flex()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                div()
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(if busy {
                        "Waiting for Windows to make the change…"
                    } else {
                        "Installing, repairing, removing, starting and stopping need \
                         administrator rights, which Windows asks for each time."
                    }),
            );
        let problem = self.change_problem.clone().map(|why| {
            card()
                .id("change-problem")
                .px(px(16.))
                .py(px(12.))
                .border_color(color(theme::DANGER_BORDER))
                .bg(color(theme::DANGER_SURFACE))
                .text_size(theme::ROW)
                .text_color(color(theme::REMOVED))
                .child(why)
        });
        div()
            .id("settings")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p(px(32.))
                    .gap(px(16.))
                    .max_w(px(COLUMN_WIDTH + 64.))
                    .child(heading)
                    .children(problem)
                    .child(self.product_card(components, busy, cx))
                    .children(self.collector_card(components, busy, cx))
                    .children(self.viewer_card(components, busy, cx))
                    .child(history_card(components))
                    .children(self.places_card(cx))
                    .children(self.blocked_card(cx)),
            )
            .into_any_element()
    }

    /// Both programs as one: whether they are installed, and the button that installs,
    /// finishes, replaces or removes them together.
    fn product_card(
        &self,
        components: &Components,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> ComponentCard {
        let mut card = ComponentCard::new(
            IconName::Activity,
            infernal_install::NAME,
            "The collector and the viewer, installed together for everyone who uses this \
             computer.",
        )
        .busy(busy);
        let folder = components.folder.display().to_string();
        let copy = components.exe.display().to_string();
        let missing = match (&components.collector, &components.viewer) {
            (None, None) => {
                card = card
                    .status(theme::IDLE, "Not installed")
                    .detail("Installs to", folder)
                    .detail("This copy", copy)
                    .detail("Version", components.version.clone());
                return self.offer_install(card, components, "Install", cx);
            }
            (Some(_), Some(_)) => None,
            (None, Some(_)) => Some("The collector, so nothing records"),
            (Some(_), None) => Some("The viewer"),
        };
        let update = Component::ALL
            .into_iter()
            .any(|component| components.offers_update(component));
        card = match missing {
            Some(_) => card.status(theme::WARNING, "Partly installed"),
            None if update => card.status(theme::WARNING, "Another version"),
            None => card.status(theme::SUCCESS, "Installed"),
        };
        card = card
            .detail("Installed at", folder)
            .detail("Version", versions(components));
        if let Some(missing) = missing {
            card = card.detail("Missing", missing);
        }
        if components.installed_copy {
            card = card.note("Uninstalling closes this window.");
        } else {
            card = card.detail("This copy", copy);
        }
        if missing.is_some() {
            card = self.offer_install(card, components, "Finish installing", cx);
        } else if update {
            let label = format!("Replace with {}", components.version);
            card = self.offer_install(card, components, label, cx);
        }
        card.action(
            "product-uninstall",
            "Uninstall",
            false,
            cx.listener(|this, _, _, cx| this.change(Action::Uninstall, None, cx)),
        )
    }

    /// The collector once it is installed: how its service is doing, and the buttons
    /// that start, stop and repair it.
    fn collector_card(
        &self,
        components: &Components,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<ComponentCard> {
        let component = Component::Collector;
        let installed = components.collector.as_ref()?;
        let (light, state) = match components.service {
            ServiceState::Running => (theme::SUCCESS, "Running"),
            ServiceState::Stopped => (theme::WARNING, "Stopped"),
            ServiceState::Starting => (theme::INFO, "Starting"),
            ServiceState::Stopping => (theme::INFO, "Stopping"),
            ServiceState::Missing => (theme::WARNING, "Service missing"),
            ServiceState::Unknown => (theme::IDLE, "Unknown"),
        };
        let mut card = ComponentCard::new(
            IconName::Radar,
            "Collector",
            "The service that records which programs use the network, from the moment \
             Windows starts.",
        )
        .busy(busy)
        .status(light, state)
        .detail("Program", installed.path.display().to_string());
        card = match components.service {
            ServiceState::Running => self.action(card, component, Action::Stop, "Stop", false, cx),
            ServiceState::Stopped => self.action(card, component, Action::Start, "Start", true, cx),
            _ => card,
        };
        // Installing again puts the program back, registers the service and starts it.
        let lost = components.service == ServiceState::Missing;
        Some(self.offer_repair(card, components, component, lost, cx))
    }

    /// The viewer once it is installed, and the button that repairs it.
    fn viewer_card(
        &self,
        components: &Components,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<ComponentCard> {
        let installed = components.viewer.as_ref()?;
        let card = ComponentCard::new(
            IconName::AppWindow,
            "Viewer",
            "This window, in the Start Menu for everyone who uses this computer.",
        )
        .busy(busy)
        .status(theme::SUCCESS, "Installed")
        .detail("Program", installed.path.display().to_string());
        Some(self.offer_repair(card, components, Component::Viewer, false, cx))
    }

    /// The databases that say where destinations are, and the button that fetches them.
    fn places_card(&self, cx: &mut Context<Self>) -> Option<ComponentCard> {
        let status = self.places_status.as_ref()?;
        let mut card = ComponentCard::new(
            IconName::Globe,
            "Places",
            "Which country and network each destination is in, from two databases kept \
             on this computer, so looking a destination up tells nobody.",
        )
        .busy(self.places_fetching)
        .detail("Kept at", status.folder.display().to_string());
        card = match status.fetched {
            Some(fetched) => card
                .status(theme::SUCCESS, "Downloaded")
                .detail(
                    "Fetched",
                    format::ago(fetched.elapsed().unwrap_or_default()),
                )
                .detail("Size", format::size(status.bytes)),
            None if self.places_fetching => card.status(theme::INFO, "Downloading"),
            None => card.status(theme::IDLE, "Not downloaded"),
        };
        let note = match &self.places_problem {
            Some(why) => why.clone(),
            None => format!(
                "Downloading fetches both from download.db-ip.com, which publishes new ones \
                 each month. {}.",
                infernal_places::CREDIT
            ),
        };
        let label = if status.fetched.is_some() {
            "Download again"
        } else {
            "Download"
        };
        Some(card.note(note).action(
            "places-fetch",
            label,
            status.fetched.is_none(),
            cx.listener(|this, _, _, cx| this.read_places(true, cx)),
        ))
    }

    /// The programs kept off the network, each with a button to let it back on. Nothing
    /// while none is blocked.
    fn blocked_card(&self, cx: &mut Context<Self>) -> Option<ComponentCard> {
        if self.blocked.is_empty() {
            return None;
        }
        let mut card = ComponentCard::new(
            IconName::Radar,
            "Blocked programs",
            "Kept off the network by Windows Firewall rules, which stay when Infernal \
             Warden is uninstalled.",
        )
        .busy(self.block_changing);
        for (index, path) in self.blocked.iter().enumerate() {
            let program = path.clone();
            card = card
                .detail(format::name(path).to_owned(), path.clone())
                .action(
                    format!("unblock-{index}"),
                    format!("Unblock {}", format::name(path)),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.read_blocked(Some((program.clone(), false)), cx);
                    }),
                );
        }
        if let Some(why) = &self.block_problem {
            card = card.note(why.clone());
        }
        Some(card)
    }

    /// The button that installs both programs from this copy, or why there is none.
    fn offer_install(
        &self,
        card: ComponentCard,
        components: &Components,
        label: impl Into<gpui_kit::SharedString>,
        cx: &mut Context<Self>,
    ) -> ComponentCard {
        if components.has_source {
            card.action(
                "product-install",
                label,
                true,
                cx.listener(|this, _, _, cx| this.change(Action::Install, None, cx)),
            )
        } else {
            card.note(
                "The collector's program isn't beside this copy of the viewer, and it does \
                 the installing.",
            )
        }
    }

    /// The button that installs `component` again from this copy, when there is a copy
    /// to install from.
    fn offer_repair(
        &self,
        card: ComponentCard,
        components: &Components,
        component: Component,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> ComponentCard {
        if components.has_source {
            self.action(card, component, Action::Install, "Repair", primary, cx)
        } else {
            card
        }
    }

    fn action(
        &self,
        card: ComponentCard,
        component: Component,
        action: Action,
        label: impl Into<gpui_kit::SharedString>,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> ComponentCard {
        card.action(
            format!("{}-{}", component.id(), action.id()),
            label,
            primary,
            cx.listener(move |this, _, _, cx| this.change(action, Some(component), cx)),
        )
    }
}

/// The installed version, each program's when they differ, and this copy's when it is
/// another.
fn versions(components: &Components) -> String {
    let of = |component| {
        components
            .installed(component)
            .map(|installed| installed.version.as_str())
    };
    let installed = match (of(Component::Collector), of(Component::Viewer)) {
        (Some(collector), Some(viewer)) if collector != viewer => {
            format!("collector {collector}, viewer {viewer}")
        }
        (Some(version), _) | (None, Some(version)) => version.to_owned(),
        (None, None) => String::new(),
    };
    if components.installed_copy || installed == components.version {
        installed
    } else {
        format!("{installed}; this copy is {}", components.version)
    }
}

fn history_card(components: &Components) -> ComponentCard {
    ComponentCard::new(
        IconName::Database,
        "History",
        "What the collector has recorded. Uninstalling leaves it where it is.",
    )
    .detail("Kept at", components.history.display().to_string())
    .detail(
        "Size",
        match components.history_bytes {
            Some(bytes) => format::size(bytes),
            None => String::from("Nothing recorded yet"),
        },
    )
    .note(
        "Traffic is kept minute by minute for 30 days and hour by hour for a year, then \
         dropped.",
    )
}
