//! Traffic over time as a row of bars, one for each moment: how much was received, with
//! how much was sent stacked on top.

use gpui_kit::{
    App, IntoElement, ParentElement, RenderOnce, Styled, Window,
    component::{h_flex, v_flex},
    div, px,
};

use crate::theme::{self, color};

/// How tall the tallest bar is.
const HEIGHT: f32 = 72.;

/// The bars, oldest first, each the bytes sent and received in its moment.
#[derive(IntoElement)]
pub struct TrafficChart {
    moments: Vec<(u64, u64)>,
}

impl TrafficChart {
    pub fn new(moments: Vec<(u64, u64)>) -> Self {
        Self { moments }
    }
}

impl RenderOnce for TrafficChart {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let most = self
            .moments
            .iter()
            .map(|(sent, received)| sent + received)
            .max()
            .unwrap_or(0)
            .max(1) as f32;
        // The smallest traffic still shows as a line.
        let height = |bytes: u64| {
            if bytes == 0 {
                0.
            } else {
                (bytes as f32 / most * HEIGHT).max(1.)
            }
        };
        h_flex()
            .w_full()
            .h(px(HEIGHT))
            .items_end()
            .gap(px(2.))
            .children(self.moments.into_iter().map(|(sent, received)| {
                v_flex()
                    .flex_1()
                    .min_w(px(1.))
                    .rounded_t(px(2.))
                    .overflow_hidden()
                    .child(div().h(px(height(sent))).bg(color(theme::ACCENT)))
                    .child(div().h(px(height(received))).bg(color(theme::INFO)))
            }))
    }
}

/// The chart's key: which colour is which.
pub fn chart_key() -> impl IntoElement {
    let entry = |hex, label: &'static str| {
        h_flex()
            .gap(px(6.))
            .child(div().size(px(8.)).rounded(px(2.)).bg(color(hex)))
            .child(label)
    };
    h_flex()
        .gap(px(14.))
        .text_size(theme::META)
        .text_color(color(theme::TEXT_MUTED))
        .child(entry(theme::ACCENT, "Sent"))
        .child(entry(theme::INFO, "Received"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_test::Ui;

    #[test]
    fn bars_stack_sent_on_received() {
        let mut ui = Ui::new();
        let window = ui.preview(520., 150., |_, _| {
            let moments = (0..40u64)
                .map(|at| match at {
                    // A gap, and one moment far above the rest.
                    10..14 => (0, 0),
                    30 => (4_000, 60_000),
                    _ => (200 * (at % 5), 3_000 * (1 + at % 7)),
                })
                .collect();
            v_flex()
                .gap(px(10.))
                .child(TrafficChart::new(moments))
                .child(chart_key())
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "traffic_chart");
    }
}
