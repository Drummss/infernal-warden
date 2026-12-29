//! The icon in the taskbar's notification area, which the app stays behind while its
//! window is closed. A click on it brings the window back, and its menu also quits.

use anyhow::{Context as _, Result};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuId, MenuItem},
};

/// What the person asked of the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Open,
    Quit,
}

pub struct Tray {
    /// The icon is there for as long as this is.
    _icon: TrayIcon,
    open: MenuId,
    quit: MenuId,
}

impl Tray {
    /// Puts the icon in the notification area. It must be made on the thread that runs
    /// the app's windows, whose messages carry its clicks.
    pub fn new() -> Result<Self> {
        let open = MenuItem::new("Open Infernal Supervisor", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append(&open).context("making the icon's menu")?;
        menu.append(&quit).context("making the icon's menu")?;
        // The icon the build links into the executable, numbered 1.
        let image = Icon::from_resource(1, None).context("loading the app's icon")?;
        let icon = TrayIconBuilder::new()
            .with_icon(image)
            .with_tooltip("Infernal Supervisor")
            .with_menu(Box::new(menu))
            // A left click opens the window; the menu is for the right button.
            .with_menu_on_left_click(false)
            .build()
            .context("adding the icon to the notification area")?;
        Ok(Self {
            _icon: icon,
            open: open.id().clone(),
            quit: quit.id().clone(),
        })
    }

    /// What was asked since the last call, if anything. Quitting wins over opening.
    pub fn take(&self) -> Option<Asked> {
        let mut asked = None;
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            let opens = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if opens && asked.is_none() {
                asked = Some(Asked::Open);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.quit {
                asked = Some(Asked::Quit);
            } else if event.id == self.open && asked.is_none() {
                asked = Some(Asked::Open);
            }
        }
        asked
    }
}
