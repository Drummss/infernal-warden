//! The New page: the destinations programs reached for the first time over the period,
//! newest first.

use std::time::SystemTime;

use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    assets::IconName,
    component::{scroll::ScrollableElement as _, v_flex},
    div, px,
};
use infernal_store::CONTACTS;

use super::Viewer;
use crate::{
    components::{ContactRow, ContactTable, notice},
    format,
};

impl Viewer {
    pub(super) fn render_new(&self) -> AnyElement {
        if let Some(notice) = self.history_notice() {
            return notice;
        }
        let Some(read) = self.history() else {
            return div().into_any_element();
        };
        if read.contacts.is_empty() {
            return notice(
                IconName::Radar,
                "Nothing new",
                format!(
                    "No program reached a destination for the first time in {}.",
                    self.period.phrase()
                ),
            )
            .into_any_element();
        }
        let now = SystemTime::now();
        let rows = read
            .contacts
            .iter()
            .map(|contact| ContactRow {
                when: format::ago(now.duration_since(contact.at).unwrap_or_default()).into(),
                program: format::name(&contact.program).to_owned().into(),
                destination: contact.destination.clone().into(),
                new_program: contact.new_program,
            })
            .collect();
        let about = if read.contacts.len() >= CONTACTS {
            format!(
                "The {CONTACTS} newest destinations programs reached for the first time in {}.",
                self.period.phrase()
            )
        } else {
            format!(
                "Destinations programs reached for the first time in {}.",
                self.period.phrase()
            )
        };
        div()
            .id("new")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p(px(32.))
                    .gap(px(20.))
                    .child(Self::page_heading("New destinations", Some(about)))
                    .child(ContactTable::new(rows)),
            )
            .into_any_element()
    }
}
