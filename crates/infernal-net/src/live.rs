//! The live feed: what each program exchanged in the last second or so, sent from the
//! collector to whoever is watching, over a named pipe on this computer.
//!
//! The collector [`serve`]s the pipe and writes a line for each [`Activity`]; a reader
//! [`follow`]s it. The pipe only goes one way, and anyone signed in to this computer may
//! read it, as they may read the history. Nothing is kept for a reader that isn't
//! connected: the history is where the past is.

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
pub const PIPE: &str = r"\\.\pipe\infernal-supervisor-live";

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

    /// The collector's end and a reader's, over a pipe of the test's own.
    #[cfg(windows)]
    #[test]
    fn a_reader_gets_what_the_server_sends_while_it_is_connected() {
        let pipe = format!(r"\\.\pipe\infernal-supervisor-test-{}", std::process::id());
        let following = client::follow_pipe(pipe.clone());
        assert!(!following.connected());

        let feed = server::serve_pipe(&pipe).unwrap();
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
}
