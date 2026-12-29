//! Icons in the app's colours.

use gpui_kit::{Styled, Svg, assets::IconName, px, svg};

use crate::theme::color;

/// The icon `name`, `size` pixels square, in the colour `hex`.
pub fn icon(name: IconName, size: f32, hex: u32) -> Svg {
    svg()
        .path(name.path())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color(hex))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement as _, ParentElement as _, assets::IconName, component::h_flex, px};

    use super::*;
    use crate::{theme, ui_test::Ui};

    #[test]
    fn icons() {
        let mut ui = Ui::new();
        let window = ui.preview(160., 60., |_, _| {
            h_flex()
                .gap(px(12.))
                .child(icon(IconName::Activity, 16., theme::ACCENT))
                .child(icon(IconName::ArrowUp, 14., theme::TEXT_MUTED))
                .child(icon(IconName::ArrowDown, 14., theme::TEXT_MUTED))
                .child(icon(IconName::Radar, 16., theme::TEXT))
                .into_any_element()
        });
        ui.assert_snapshot(window.into(), "icons");
    }
}
