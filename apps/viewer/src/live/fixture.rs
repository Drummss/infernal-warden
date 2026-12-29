//! A live feed a test makes up.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use infernal_net::{
    Protocol,
    live::{Activity, Behind},
};

use super::{Arrived, Live};

/// The moment the fixture's clock starts at.
pub const START: u64 = 1_800_000_000;

pub struct Fixture {
    connected: Cell<bool>,
    behind: Cell<Option<Behind>>,
    waiting: RefCell<Vec<Activity>>,
    now: Cell<u64>,
}

impl Fixture {
    /// A feed with no collector behind it.
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            connected: Cell::new(false),
            behind: Cell::new(None),
            waiting: RefCell::new(Vec::new()),
            now: Cell::new(START),
        })
    }

    /// A collector starts serving the feed, or stops.
    pub fn connect(&self, connected: bool) {
        self.connected.set(connected);
    }

    /// A collector serves a feed of another version than the app reads.
    pub fn mismatch(&self, behind: Behind) {
        self.connected.set(true);
        self.behind.set(Some(behind));
    }

    /// `activity` arrives, to be taken on the next ask.
    pub fn send(&self, activity: Vec<Activity>) {
        self.waiting.borrow_mut().extend(activity);
    }

    /// Moves the clock on.
    pub fn pass(&self, seconds: u64) {
        self.now.set(self.now.get() + seconds);
    }
}

impl Live for Fixture {
    fn take(&self) -> Arrived {
        Arrived {
            connected: self.connected.get(),
            behind: self.behind.get(),
            activity: std::mem::take(&mut self.waiting.borrow_mut()),
        }
    }

    fn now(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.now.get())
    }
}

/// `program` exchanging with `destination` on TCP 443, `ago` seconds before the start.
pub fn activity(ago: u64, program: &str, destination: &str, sent: u64, received: u64) -> Activity {
    Activity {
        at: UNIX_EPOCH + Duration::from_secs(START - ago),
        program: program.to_owned(),
        destination: destination.to_owned(),
        protocol: Protocol::Tcp,
        port: 443,
        sent,
        received,
        connections: 0,
    }
}

/// A browser streaming and a sync client uploading over the last minute.
pub fn minute() -> Vec<Activity> {
    const FIREFOX: &str = r"C:\Program Files\Mozilla Firefox\firefox.exe";
    const SYNC: &str = r"C:\Users\you\AppData\Local\Sync\sync-client.exe";
    let mut all = Vec::new();
    for ago in 0..50 {
        // Uneven, so the chart has a shape.
        let wave = 1 + (ago * 7) % 5;
        all.push(activity(
            ago,
            FIREFOX,
            "video.example.com",
            18_000 * wave,
            640_000 * wave,
        ));
        if ago % 3 == 0 {
            all.push(activity(ago, SYNC, "storage.example.com", 220_000, 4_000));
        }
    }
    all.push(activity(4, FIREFOX, "api.example.org", 2_400, 9_100));
    all
}
