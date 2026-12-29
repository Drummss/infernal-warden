//! The Live page: what the collector's feed brought in the last minute, second by second
//! and added up for each program and destination.

#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, time::SystemTime};

use gpui_kit::{
    AnyElement, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    assets::IconName,
    component::{h_flex, scroll::ScrollableElement as _, v_flex},
    div, px,
};
use infernal_net::live::{Activity, Behind};
use infernal_store::Totals;

use super::{LIVE_WINDOW, Viewer};
use crate::{
    components::{DestinationTable, TrafficChart, card, chart_key, notice, stat},
    format,
    theme::{self, color},
};

/// How many rows the page lists before leaving the quietest out.
const ROWS: usize = 100;

impl Viewer {
    pub(super) fn render_live(&self) -> AnyElement {
        if let Some(behind) = self.live_behind {
            return notice(
                IconName::Radar,
                match behind {
                    Behind::Collector => "The collector is older than this app",
                    Behind::Reader => "The collector is newer than this app",
                },
                match behind {
                    Behind::Collector => {
                        "It is recording, and sends what is happening now in a form this app \
                         no longer reads. Settings can replace it with this version."
                    }
                    Behind::Reader => {
                        "It is recording, and sends what is happening now in a form this app \
                         doesn't read yet. Updating this app brings Live back."
                    }
                },
            )
            .into_any_element();
        }
        if !self.live_connected && self.recent.is_empty() {
            return notice(
                IconName::Radar,
                "Nothing is recording",
                "The live feed comes from the collector while it runs. Settings shows \
                 whether it is installed and starts it.",
            )
            .into_any_element();
        }
        let now = self.live.now();
        let seconds = per_second(&self.recent, now);
        // The second before this one, which is the latest the collector has sent whole.
        let (sending, receiving) = seconds[seconds.len() - 2];
        let rows = active(&self.recent);
        let programs = rows
            .iter()
            .map(|(program, _, _)| program)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let heading = v_flex()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Live"),
            )
            .child(
                div()
                    .text_size(theme::ROW)
                    .text_color(color(theme::TEXT_MUTED))
                    .child(if self.live_connected {
                        "What programs are sending and receiving now, from the collector."
                    } else {
                        "The collector stopped. This is the last minute it sent."
                    }),
            );
        let figures = h_flex()
            .gap(px(12.))
            .child(stat("Sending", format!("{}/s", format::size(sending))))
            .child(stat("Receiving", format!("{}/s", format::size(receiving))))
            .child(stat("Programs", programs.to_string()))
            .child(stat("Destinations", rows.len().to_string()));
        let chart = card()
            .p(px(16.))
            .gap(px(12.))
            .child(
                h_flex()
                    .justify_between()
                    .text_size(theme::META)
                    .text_color(color(theme::TEXT_MUTED))
                    .child("The last minute, second by second")
                    .child(chart_key()),
            )
            .child(TrafficChart::new(seconds));
        let shown: Vec<_> = rows.into_iter().take(ROWS).collect();
        div()
            .id("live")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p(px(32.))
                    .gap(px(20.))
                    .child(heading)
                    .child(figures)
                    .child(chart)
                    .child(DestinationTable::by_program(shown)),
            )
            .into_any_element()
    }
}

/// The bytes sent and received in each second of the minute up to `now`, oldest first.
fn per_second(recent: &[Activity], now: SystemTime) -> Vec<(u64, u64)> {
    let mut seconds = vec![(0, 0); LIVE_WINDOW.as_secs() as usize];
    for activity in recent {
        let Ok(ago) = now.duration_since(activity.at) else {
            continue;
        };
        if ago < LIVE_WINDOW {
            let at = seconds.len() - 1 - ago.as_secs() as usize;
            seconds[at].0 += activity.sent;
            seconds[at].1 += activity.received;
        }
    }
    seconds
}

/// What each program exchanged with each destination, busiest first, each row led by the
/// program's name.
fn active(recent: &[Activity]) -> Vec<(String, String, Totals)> {
    let mut rows: BTreeMap<(&str, &str), Totals> = BTreeMap::new();
    for activity in recent {
        let totals = rows
            .entry((&activity.program, &activity.destination))
            .or_default();
        totals.sent += activity.sent;
        totals.received += activity.received;
        totals.connections += activity.connections;
        totals.ports.insert((activity.protocol, activity.port));
    }
    let mut rows: Vec<_> = rows
        .into_iter()
        .map(|((program, destination), totals)| {
            (
                format::name(program).to_owned(),
                destination.to_owned(),
                totals,
            )
        })
        .collect();
    rows.sort_by_key(|(_, _, totals)| std::cmp::Reverse(totals.sent + totals.received));
    rows
}

#[cfg(test)]
mod unit {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::live::fixture::{START, activity};

    #[test]
    fn each_second_adds_up_what_arrived_in_it() {
        let recent = [
            activity(0, "a", "x", 5, 50),
            activity(0, "b", "y", 1, 2),
            activity(59, "a", "x", 7, 0),
            // Left out: a minute old, and from a clock ahead of this one.
            activity(60, "a", "x", 100, 100),
        ];
        let now = UNIX_EPOCH + Duration::from_secs(START);
        let seconds = per_second(&recent, now);
        assert_eq!(seconds.len(), 60);
        assert_eq!(seconds[59], (6, 52));
        assert_eq!(seconds[0], (7, 0));
        assert_eq!(seconds[1..59], vec![(0, 0); 58]);
        // Half a minute earlier, the oldest two are inside the minute.
        let earlier = per_second(&recent, now - Duration::from_secs(30));
        assert_eq!(earlier[29], (100, 100));
        assert_eq!(earlier[30], (7, 0));
    }

    #[test]
    fn the_busiest_program_and_destination_come_first() {
        let rows = active(&[
            activity(1, r"C:\quiet.exe", "x", 1, 1),
            activity(2, r"C:\loud.exe", "y", 10, 10),
            activity(3, r"C:\loud.exe", "y", 10, 10),
        ]);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].0.as_str(), rows[0].1.as_str()), ("loud.exe", "y"));
        assert_eq!(rows[0].2.sent, 20);
        assert_eq!(rows[1].0, "quiet.exe");
    }
}
