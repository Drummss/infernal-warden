//! The live feed: what each program exchanged in the last second or so, sent from the
//! collector to whoever is watching, over a named pipe on this computer.
//!
//! The collector [`serve`]s the pipe and writes a line for each [`Activity`]; a reader
//! [`follow`]s it. The pipe only goes one way, and anyone signed in to this computer may
//! read it, as they may read the history. Nothing is kept for a reader that isn't
//! connected: the history is where the past is.
//!
//! The first line a reader gets is a [`greeting`] with the feed's [`VERSION`]. A reader
//! shows nothing from a feed of another version, which it might misread, and says which
//! of the two is [`Behind`].

#[cfg(windows)]
mod client;
#[cfg(windows)]
mod server;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
pub use client::{Following, follow};
#[cfg(windows)]
pub use server::{Feed, serve};

use crate::Protocol;

/// The pipe's name.
pub const PIPE: &str = r"\\.\pipe\infernal-warden-live";

/// The version of what the feed's lines hold, which goes up whenever a reader of the
/// version before would misread them.
pub const VERSION: u32 = 1;

/// What a greeting starts with.
const GREETING: &str = "infernal-warden-live";

/// Which end of a feed is the older, when the two are of different versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Behind {
    /// The collector serves an older feed than the reader understands.
    Collector,
    /// The collector serves a newer feed than the reader understands.
    Reader,
}

/// The line a feed of `version` starts with, without its line end.
fn greeting(version: u32) -> String {
    format!("{GREETING}\t{version}")
}

/// What `line`, the first of a feed, says of the feed against this reader: `None` when
/// they are the same version. A feed from before there were versions has no greeting.
fn behind(line: &str) -> Option<Behind> {
    let mut fields = line.trim_end_matches(['\r', '\n']).split('\t');
    let version = (fields.next() == Some(GREETING))
        .then(|| fields.next()?.parse::<u32>().ok())
        .flatten();
    match version {
        Some(version) if version == VERSION => None,
        Some(version) if version > VERSION => Some(Behind::Reader),
        _ => Some(Behind::Collector),
    }
}

/// What one program exchanged with one remote end over a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    /// When the moment ended, to the second.
    pub at: SystemTime,
    /// The path of the program's executable.
    pub program: String,
    /// The name the remote address was looked up under, or else the address.
    pub destination: String,
    pub protocol: Protocol,
    /// The remote end's port.
    pub port: u16,
    pub sent: u64,
    pub received: u64,
    /// Connections opened, in either direction.
    pub connections: u64,
}

impl Activity {
    /// The activity as one line of the feed, without its line end: its fields with tabs
    /// between them. A tab or line end in a name would break that, so they become spaces.
    pub fn line(&self) -> String {
        let seconds = self
            .at
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let protocol = match self.protocol {
            Protocol::Tcp => "tcp",
            Protocol::Udp => "udp",
        };
        format!(
            "{seconds}\t{}\t{}\t{protocol}\t{}\t{}\t{}\t{}",
            plain(&self.program),
            plain(&self.destination),
            self.port,
            self.sent,
            self.received,
            self.connections
        )
    }

    /// The activity a line of the feed holds, or `None` for a line that isn't one, such
    /// as one a later version adds.
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.trim_end_matches(['\r', '\n']).split('\t');
        let activity = Self {
            at: UNIX_EPOCH + Duration::from_secs(fields.next()?.parse().ok()?),
            program: fields.next()?.to_owned(),
            destination: fields.next()?.to_owned(),
            protocol: match fields.next()? {
                "tcp" => Protocol::Tcp,
                "udp" => Protocol::Udp,
                _ => return None,
            },
            port: fields.next()?.parse().ok()?,
            sent: fields.next()?.parse().ok()?,
            received: fields.next()?.parse().ok()?,
            connections: fields.next()?.parse().ok()?,
        };
        fields.next().is_none().then_some(activity)
    }
}

fn plain(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity() -> Activity {
        Activity {
            at: UNIX_EPOCH + Duration::from_secs(1_800_000_000),
            program: String::from(r"C:\Program Files\App\app.exe"),
            destination: String::from("api.example.com"),
            protocol: Protocol::Udp,
            port: 443,
            sent: 1200,
            received: 34,
            connections: 1,
        }
    }

    #[test]
    fn a_line_reads_back_as_what_was_written() {
        let line = activity().line();
        assert_eq!(
            line,
            "1800000000\tC:\\Program Files\\App\\app.exe\tapi.example.com\tudp\t443\t1200\t34\t1"
        );
        assert_eq!(Activity::parse(&format!("{line}\r\n")), Some(activity()));
    }

    #[test]
    fn a_tab_in_a_name_doesn_t_shift_the_fields() {
        let odd = Activity {
            destination: String::from("odd\tname"),
            ..activity()
        };
        assert_eq!(
            Activity::parse(&odd.line()).unwrap().destination,
            "odd name"
        );
    }

    #[test]
    fn a_line_that_isn_t_an_activity_is_left_out() {
        assert_eq!(Activity::parse(""), None);
        assert_eq!(Activity::parse("hello 2"), None);
        assert_eq!(
            Activity::parse(&format!("{}\textra", activity().line())),
            None
        );
        assert_eq!(
            Activity::parse(&activity().line().replace("udp", "sctp")),
            None
        );
    }

    #[test]
    fn a_greeting_says_which_end_is_behind() {
        assert_eq!(behind(&greeting(VERSION)), None);
        assert_eq!(behind(&format!("{}\r\n", greeting(VERSION))), None);
        assert_eq!(behind(&greeting(VERSION + 1)), Some(Behind::Reader));
        assert_eq!(behind(&greeting(VERSION - 1)), Some(Behind::Collector));
        // A collector from before there were versions starts with an activity.
        assert_eq!(behind(&activity().line()), Some(Behind::Collector));
        assert_eq!(behind(""), Some(Behind::Collector));
        // A greeting isn't taken for an activity.
        assert_eq!(Activity::parse(&greeting(VERSION)), None);
    }

    /// The collector's end and a reader's, over a pipe of the test's own.
    #[cfg(windows)]
    #[test]
    fn a_reader_gets_what_the_server_sends_while_it_is_connected() {
        let pipe = format!(r"\\.\pipe\infernal-warden-test-{}", std::process::id());
        let following = client::follow_pipe(pipe.clone());
        assert!(!following.connected());

        let feed = server::serve_pipe(&pipe, VERSION).unwrap();
        let waited = std::time::Instant::now();
        while feed.watchers() == 0 {
            assert!(
                waited.elapsed() < Duration::from_secs(10),
                "nobody connected"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        feed.send(&[activity(), activity()]);
        let mut got = Vec::new();
        while got.len() < 2 {
            assert!(
                waited.elapsed() < Duration::from_secs(10),
                "nothing arrived"
            );
            got.extend(following.take());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(got, [activity(), activity()]);
        assert!(following.connected());
        assert_eq!(following.behind(), None);

        // With the server gone, the reader says so and waits for the next one.
        drop(feed);
        while following.connected() {
            assert!(
                waited.elapsed() < Duration::from_secs(10),
                "still connected"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A reader shows nothing from a feed of another version, and says who is behind.
    #[cfg(windows)]
    #[test]
    fn a_reader_takes_nothing_from_a_feed_of_another_version() {
        let pipe = format!(
            r"\\.\pipe\infernal-warden-test-newer-{}",
            std::process::id()
        );
        let feed = server::serve_pipe(&pipe, VERSION + 1).unwrap();
        let following = client::follow_pipe(pipe);
        let waited = std::time::Instant::now();
        while following.behind().is_none() {
            assert!(
                waited.elapsed() < Duration::from_secs(10),
                "no greeting arrived"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(following.behind(), Some(Behind::Reader));
        assert!(following.connected());

        feed.send(&[activity()]);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(following.take(), []);
    }
}
