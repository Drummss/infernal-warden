//! Telling the person something while they look elsewhere: [`Local`] shows a Windows
//! notification, which the app uses; tests collect what was said instead.
//!
//! [`Watch`] is what does the telling. It belongs to the app, not to a window, so it goes
//! on while the window is closed and the app sits in the notification area.

use std::{
    collections::HashSet,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui_kit::{Context, Task};
use infernal_store::Contact;

use crate::history::History;

/// How often the history is asked for new first contacts.
pub const REFRESH: Duration = Duration::from_secs(5);

/// How far back each asking looks, which is longer than the history takes to hold a
/// first contact.
const BACK: Duration = Duration::from_secs(60 * 60);

/// How long after a first contact the history may take to hold it: the collector writes
/// each minute as it ends, and files a contact under the minute it began in.
const CONTACT_DELAY: Duration = Duration::from_secs(3 * 60);

/// Shows a notification with a title and a line under it.
pub trait Alerts {
    fn tell(&self, title: &str, body: &str);
}

/// Tells the first contacts that happened since the last look from the ones a look
/// merely hadn't covered before.
#[derive(Default)]
pub struct Fresh {
    /// The first contacts seen so far, each a program and a destination, and when the
    /// last look was. Nothing until the first look.
    known: Option<(HashSet<(String, String)>, SystemTime)>,
}

impl Fresh {
    /// The contacts in `contacts` that happened since the last look. What the history
    /// held at the first look is not news, and neither are the older contacts a look
    /// further back brings.
    pub fn take(&mut self, contacts: &[Contact]) -> Vec<Contact> {
        let now = SystemTime::now();
        let key = |contact: &Contact| (contact.program.clone(), contact.destination.clone());
        let Some((known, last)) = &mut self.known else {
            self.known = Some((contacts.iter().map(key).collect(), now));
            return Vec::new();
        };
        let recent = *last - CONTACT_DELAY;
        let fresh = contacts
            .iter()
            .filter(|contact| known.insert(key(contact)) && contact.at >= recent)
            .cloned()
            .collect();
        *last = now;
        fresh
    }
}

/// Watches the history and says when a program uses the network for the first time.
pub struct Watch {
    fresh: Fresh,
    alerts: Rc<dyn Alerts>,
    _watching: Task<()>,
}

impl Watch {
    pub fn new(history: Arc<dyn History>, alerts: Rc<dyn Alerts>, cx: &mut Context<Self>) -> Self {
        let watching = cx.spawn(async move |this, cx| {
            loop {
                let history = history.clone();
                let contacts = cx
                    .background_executor()
                    .spawn(async move { history.contacts(SystemTime::now() - BACK) })
                    .await;
                // A history that can't be read has nothing to tell; the window says why.
                if let Ok(contacts) = contacts
                    && this.update(cx, |this, _| this.look(&contacts)).is_err()
                {
                    break;
                }
                cx.background_executor().timer(REFRESH).await;
            }
        });
        Self {
            fresh: Fresh::default(),
            alerts,
            _watching: watching,
        }
    }

    fn look(&mut self, contacts: &[Contact]) {
        let fresh = self.fresh.take(contacts);
        let new: Vec<&Contact> = fresh.iter().filter(|contact| contact.new_program).collect();
        let Some(first) = new.first() else {
            return;
        };
        let name = |contact: &Contact| crate::format::name(&contact.program).to_owned();
        let (title, body) = match new.len() {
            1 => (
                format!("{} used the network for the first time", name(first)),
                format!("It reached {}.", first.destination),
            ),
            count => (
                format!("{count} programs used the network for the first time"),
                new.iter()
                    .map(|contact| name(contact))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        };
        self.alerts.tell(&title, &body);
    }
}

/// This computer's notifications.
pub struct Local;

/// Shows the notification through Windows PowerShell, which reaches the notification API
/// without this program holding any unsafe code. Windows files it under PowerShell's name,
/// the app the id belongs to.
#[cfg(windows)]
const SCRIPT: &str = r"
$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$type = [Windows.UI.Notifications.ToastTemplateType]::ToastText02
$toast = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent($type)
$lines = $toast.GetElementsByTagName('text')
$null = $lines.Item(0).AppendChild($toast.CreateTextNode($env:INFERNAL_TITLE))
$null = $lines.Item(1).AppendChild($toast.CreateTextNode($env:INFERNAL_BODY))
$app = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show(
    [Windows.UI.Notifications.ToastNotification]::new($toast))
";

#[cfg(windows)]
impl Alerts for Local {
    fn tell(&self, title: &str, body: &str) {
        use std::os::windows::process::CommandExt as _;

        // It runs by itself: a notification that fails to show has nowhere to say so.
        let _ = std::process::Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                SCRIPT,
            ])
            .env("INFERNAL_TITLE", title)
            .env("INFERNAL_BODY", body)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(infernal_install::CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(not(windows))]
impl Alerts for Local {
    fn tell(&self, _: &str, _: &str) {}
}

#[cfg(test)]
pub mod fixture {
    use std::{cell::RefCell, rc::Rc};

    use super::Alerts;

    /// Keeps what was said, title then body.
    #[derive(Default)]
    pub struct Fixture {
        pub said: RefCell<Vec<(String, String)>>,
    }

    impl Fixture {
        pub fn new() -> Rc<Self> {
            Rc::new(Self::default())
        }
    }

    impl Alerts for Fixture {
        fn tell(&self, title: &str, body: &str) {
            self.said
                .borrow_mut()
                .push((title.to_owned(), body.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::AppContext as _;

    use super::{fixture::Fixture as Said, *};
    use crate::{
        history::fixture::{self, Fixture},
        ui_test::Ui,
    };

    const FIREFOX: &str = r"C:\Program Files\Mozilla Firefox\firefox.exe";

    #[test]
    fn a_program_new_to_the_network_is_announced_once_with_no_window_open() {
        let mut ui = Ui::new();
        let history = Fixture::of(fixture::day());
        // Already in the history when the watch starts, so not news.
        history.contact(
            Duration::from_secs(60),
            r"C:\Old\old.exe",
            "old.example.com",
            true,
        );
        let said = Said::new();
        let _watch = {
            let (history, said) = (history.clone(), said.clone());
            ui.cx
                .update(|cx| cx.new(|cx| Watch::new(history, said, cx)))
        };
        ui.cx.run_until_parked();
        assert!(said.said.borrow().is_empty());

        // A known program reaching somewhere new is for the New page, not a notification.
        history.contact(Duration::ZERO, FIREFOX, "fonts.example.org", false);
        history.contact(
            Duration::ZERO,
            r"C:\Tools\updater.exe",
            "updates.example.com",
            true,
        );
        ui.cx.advance_clock(REFRESH);
        ui.cx.run_until_parked();
        assert_eq!(
            *said.said.borrow(),
            [(
                String::from("updater.exe used the network for the first time"),
                String::from("It reached updates.example.com."),
            )]
        );

        ui.cx.advance_clock(REFRESH);
        ui.cx.run_until_parked();
        assert_eq!(said.said.borrow().len(), 1);
    }

    #[test]
    fn several_new_programs_share_one_notification() {
        let mut ui = Ui::new();
        let history = Fixture::of(fixture::day());
        let said = Said::new();
        let _watch = {
            let (history, said) = (history.clone(), said.clone());
            ui.cx
                .update(|cx| cx.new(|cx| Watch::new(history, said, cx)))
        };
        ui.cx.run_until_parked();
        history.contact(Duration::ZERO, r"C:\Tools\one.exe", "one.example.com", true);
        history.contact(Duration::ZERO, r"C:\Tools\two.exe", "two.example.com", true);
        ui.cx.advance_clock(REFRESH);
        ui.cx.run_until_parked();
        assert_eq!(
            *said.said.borrow(),
            [(
                String::from("2 programs used the network for the first time"),
                String::from("one.exe, two.exe"),
            )]
        );
    }
}
