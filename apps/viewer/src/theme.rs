//! The window's colours, type and sizes, shared with the Infernal Daemon desktop app, and their
//! mapping onto the component kit's theme, so the kit's title bar and scrollbars match the
//! app's own views.

use gpui_kit::{
    App, Hsla, Pixels, Rgba,
    component::{Theme, ThemeMode},
    px, rgb,
};

pub const GROUND: u32 = 0x0E0E10;
pub const SIDEBAR: u32 = 0x121215;
pub const SURFACE: u32 = 0x131316;
/// A track sunk into the sidebar, which what is selected in it rises from.
pub const SUNKEN: u32 = 0x0B0B0D;
pub const RAISED: u32 = 0x16161A;
pub const HEADING: u32 = 0x17171B;
/// Behind a pill.
pub const BUBBLE: u32 = 0x1A1A1F;
pub const SELECTED: u32 = 0x232329;
pub const BORDER: u32 = 0x26262C;
/// Lines between rows inside a card.
pub const RULE: u32 = 0x222228;
/// The edge of a pill.
pub const OUTLINE: u32 = 0x2C2C33;
pub const BORDER_STRONG: u32 = 0x34343C;
pub const TEXT: u32 = 0xEDEDF0;
pub const TEXT_SECONDARY: u32 = 0xD6D6DC;
pub const TEXT_ROW: u32 = 0xC9C9D1;
pub const TEXT_MUTED: u32 = 0xA0A0AA;
pub const IDLE: u32 = 0x3A3A42;
pub const ACCENT: u32 = 0xFF7A3D;
pub const ACCENT_TEXT: u32 = 0xFFA57A;
/// The accent under the pointer, darker so white on it stays legible.
pub const ACCENT_HOVER: u32 = 0xEA6A2E;
/// Text and icons on the accent.
pub const ON_ACCENT: u32 = 0xFFFFFF;
pub const SUCCESS: u32 = 0x7FCB8F;
pub const INFO: u32 = 0x8AA4FF;
pub const WARNING: u32 = 0xE5B94E;
/// What went wrong, and what the kit draws a dangerous action in.
pub const REMOVED: u32 = 0xF2A8A8;
/// The edge and ground of a card that says what went wrong.
pub const DANGER_BORDER: u32 = 0x5A2A2E;
pub const DANGER_SURFACE: u32 = 0x1C1517;

pub const BODY: Pixels = px(14.);
pub const ROW: Pixels = px(13.);
pub const META: Pixels = px(12.);
pub const SIDEBAR_WIDTH: Pixels = px(280.);

/// The height of a card's buttons.
pub const COMPACT: Pixels = px(28.);
/// Corners: small for pills and tabs, the kit's controls, and cards.
pub const RADIUS_SM: Pixels = px(6.);
pub const RADIUS: Pixels = px(8.);
pub const RADIUS_LG: Pixels = px(10.);

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// `hex` with `alpha`, for the accent's glow around a running session.
pub fn tint(hex: u32, alpha: f32) -> Hsla {
    Rgba {
        a: alpha,
        ..rgb(hex)
    }
    .into()
}

/// Makes the kit draw in the app's dark palette.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_size = BODY;
        theme.mono_font_size = px(13.);
        theme.radius = RADIUS;
        theme.radius_lg = RADIUS_LG;
        let colors = &mut theme.colors;
        colors.background = color(GROUND);
        colors.foreground = color(TEXT);
        colors.border = color(BORDER);
        colors.input = color(BORDER_STRONG);
        colors.ring = color(ACCENT);
        colors.caret = color(ACCENT);
        colors.selection = tint(ACCENT, 0.3);
        colors.muted = color(SURFACE);
        colors.muted_foreground = color(TEXT_MUTED);
        colors.accent = color(SELECTED);
        colors.accent_foreground = color(TEXT);
        colors.popover = color(RAISED);
        colors.popover_foreground = color(TEXT);
        colors.overlay = tint(0x000000, 0.55);
        colors.primary = color(ACCENT);
        // White on orange; hovering darkens the orange, which keeps the white legible.
        colors.primary_hover = color(ACCENT_HOVER);
        colors.primary_active = color(ACCENT);
        colors.primary_foreground = color(ON_ACCENT);
        colors.secondary = color(SELECTED);
        colors.secondary_hover = color(BORDER_STRONG);
        colors.secondary_active = color(BORDER_STRONG);
        // Ghost buttons take this colour, a step quieter than text.
        colors.secondary_foreground = color(TEXT_SECONDARY);
        // A button with no variant is the canvas's secondary: raised, with a strong edge.
        colors.button = color(RAISED);
        colors.button_hover = color(SELECTED);
        colors.button_active = color(BORDER_STRONG);
        colors.button_foreground = color(TEXT);
        colors.button_primary = color(ACCENT);
        colors.button_primary_hover = color(ACCENT_HOVER);
        colors.button_primary_active = color(ACCENT);
        colors.button_primary_foreground = color(ON_ACCENT);
        colors.button_secondary = color(SELECTED);
        colors.button_secondary_hover = color(BORDER_STRONG);
        colors.button_secondary_active = color(BORDER_STRONG);
        colors.button_secondary_foreground = color(TEXT);
        colors.danger = color(REMOVED);
        colors.danger_hover = color(0xF7C4C4);
        colors.danger_active = color(REMOVED);
        colors.danger_foreground = color(0x1E0B0C);
        colors.button_danger = color(REMOVED);
        colors.button_danger_hover = color(0xF7C4C4);
        colors.button_danger_active = color(REMOVED);
        colors.button_danger_foreground = color(0x1E0B0C);
        colors.warning = color(WARNING);
        colors.warning_foreground = color(0x1E1606);
        colors.list = color(RAISED);
        colors.list_hover = color(SELECTED);
        colors.list_active = color(SELECTED);
        colors.list_active_border = color(BORDER_STRONG);
        colors.switch = color(IDLE);
        colors.switch_thumb = color(TEXT);
        colors.drag_border = color(ACCENT);
        colors.drop_target = tint(ACCENT, 0.12);
        colors.link = color(ACCENT_TEXT);
        colors.link_hover = color(TEXT);
        colors.scrollbar = tint(GROUND, 0.);
        colors.scrollbar_thumb = color(BORDER_STRONG);
        colors.scrollbar_thumb_hover = color(TEXT_MUTED);
        colors.title_bar = color(SIDEBAR);
        colors.title_bar_border = color(BORDER);
        colors.success = color(SUCCESS);
        colors.info = color(INFO);
    });
}
