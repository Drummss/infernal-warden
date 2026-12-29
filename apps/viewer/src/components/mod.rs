//! The window's building blocks: pieces that draw what they're given and keep no state of
//! their own, such as a program's row or the table of its destinations. The view owns the
//! state and composes these, passing in what to show and what a click does.
//!
//! Each is a `RenderOnce` struct, built with a constructor and builder methods, or a plain
//! function for a styled container a view adds to, such as [`card`]. Each file tests its
//! component at the bottom, with a screenshot through [`crate::ui_test::Ui`].

mod card;
mod chart;
mod component_card;
mod contacts;
mod destinations;
mod icon;
mod notice;
mod program_row;
mod segmented;

use gpui_kit::{App, BoxShadow, ClickEvent, Window, point, px};

pub use card::{card, pill, stat};
pub use chart::{TrafficChart, chart_key};
pub use component_card::ComponentCard;
pub use contacts::{ContactRow, ContactTable};
pub use destinations::DestinationTable;
pub use icon::icon;
pub use notice::notice;
pub use program_row::ProgramRow;
pub use segmented::Segmented;

use crate::theme;

/// What a click on a component does.
pub type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The soft 3 px glow in the accent around what has the keyboard's focus.
pub fn focus_ring() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: theme::tint(theme::ACCENT, 0.18),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(3.),
        inset: false,
    }]
}
