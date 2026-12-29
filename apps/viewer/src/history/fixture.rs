//! A history a test makes up, and the programs most tests show.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use anyhow::Result;
use infernal_net::Protocol;
use infernal_store::{ProgramUsage, Totals};

use super::History;

type Answer = Box<dyn Fn(Duration) -> Result<Option<Vec<ProgramUsage>>> + Send>;

/// Answers each read with what its closure returns for how far back the read goes.
pub struct Fixture {
    answer: Mutex<Answer>,
}

impl Fixture {
    pub fn new(
        answer: impl Fn(Duration) -> Result<Option<Vec<ProgramUsage>>> + Send + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            answer: Mutex::new(Box::new(answer)),
        })
    }

    /// A history holding `usage` however far back a read goes.
    pub fn of(usage: Vec<ProgramUsage>) -> Arc<Self> {
        Self::new(move |_| Ok(Some(usage.clone())))
    }

    /// Changes what later reads see, as the collector writing more does.
    pub fn set(&self, usage: Vec<ProgramUsage>) {
        *self.answer.lock().unwrap() = Box::new(move |_| Ok(Some(usage.clone())));
    }
}

impl History for Fixture {
    fn report(&self, since: SystemTime) -> Result<Option<Vec<ProgramUsage>>> {
        let back = SystemTime::now().duration_since(since).unwrap_or_default();
        (self.answer.lock().unwrap())(back)
    }
}

/// What was exchanged with one destination over TCP `ports`.
pub fn totals(sent: u64, received: u64, connections: u64, ports: &[u16]) -> Totals {
    Totals {
        sent,
        received,
        connections,
        ports: ports.iter().map(|port| (Protocol::Tcp, *port)).collect(),
    }
}

/// A program at `path` with its destinations, most sent first as the store lists them.
pub fn program(path: &str, destinations: &[(&str, Totals)]) -> ProgramUsage {
    let mut total = Totals::default();
    for (_, each) in destinations {
        total.sent += each.sent;
        total.received += each.received;
        total.connections += each.connections;
        total.ports.extend(&each.ports);
    }
    ProgramUsage {
        program: path.to_owned(),
        total,
        destinations: destinations
            .iter()
            .map(|(name, totals)| ((*name).to_owned(), totals.clone()))
            .collect(),
    }
}

/// A browser, a sync client and Windows itself, as a day's history might hold them.
pub fn day() -> Vec<ProgramUsage> {
    let mut dns = totals(4_200, 9_800, 0, &[]);
    dns.ports.insert((Protocol::Udp, 53));
    vec![
        program(
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
            &[
                (
                    "video.example.com",
                    totals(48_300_000, 2_140_000_000, 14, &[443]),
                ),
                ("api.example.org", totals(1_250_000, 8_400_000, 31, &[443])),
                (
                    "telemetry.example.net",
                    totals(310_000, 42_000, 6, &[443, 8443, 9000, 9001, 9002]),
                ),
                ("203.0.113.40", totals(2_048, 512, 1, &[80])),
            ],
        ),
        program(
            r"C:\Users\you\AppData\Local\Sync\sync-client.exe",
            &[("storage.example.com", totals(5_600_000, 720_000, 3, &[443]))],
        ),
        program("System", &[("192.168.1.1", dns)]),
    ]
}
