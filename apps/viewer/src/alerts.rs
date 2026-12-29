//! Telling the person something while they look elsewhere: [`Local`] shows a Windows
//! notification, which the app uses; tests collect what was said instead.

/// Shows a notification with a title and a line under it.
pub trait Alerts {
    fn tell(&self, title: &str, body: &str);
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
