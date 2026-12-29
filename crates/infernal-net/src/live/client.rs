//! A reader's end of the live feed.

use std::{
    fs::File,
    io::{BufRead, BufReader},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use super::{Activity, Behind, PIPE};

/// How long to wait before looking for the collector again.
const RETRY: Duration = Duration::from_secs(2);

const SAME: u8 = 0;
const COLLECTOR_BEHIND: u8 = 1;
const READER_BEHIND: u8 = 2;

/// The feed as it arrives, read on a thread of its own for as long as this is kept.
pub struct Following {
    arrived: Receiver<Activity>,
    connected: Arc<AtomicBool>,
    /// One of [`SAME`], [`COLLECTOR_BEHIND`] and [`READER_BEHIND`], for the feed
    /// connected to now.
    version: Arc<AtomicU8>,
    /// Set when this is dropped, which the thread sees between tries.
    dropped: Arc<AtomicBool>,
}

impl Drop for Following {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

impl Following {
    /// Whether a collector is serving the feed and this is connected to it.
    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// Which end is the older, when the collector connected to serves a feed of another
    /// version. Nothing arrives from such a feed.
    pub fn behind(&self) -> Option<Behind> {
        match self.version.load(Ordering::Relaxed) {
            COLLECTOR_BEHIND => Some(Behind::Collector),
            READER_BEHIND => Some(Behind::Reader),
            _ => None,
        }
    }

    /// What has arrived since the last call.
    pub fn take(&self) -> Vec<Activity> {
        self.arrived.try_iter().collect()
    }
}

/// Connects to the collector's feed, now if one is running and otherwise once one is, and
/// again whenever it comes back.
pub fn follow() -> Following {
    follow_pipe(PIPE.to_owned())
}

pub(super) fn follow_pipe(name: String) -> Following {
    let (arriving, arrived) = mpsc::channel();
    let connected = Arc::new(AtomicBool::new(false));
    let version = Arc::new(AtomicU8::new(SAME));
    let dropped = Arc::new(AtomicBool::new(false));
    let (flag, judged, gone) = (connected.clone(), version.clone(), dropped.clone());
    // A thread that can't start leaves a feed that never connects.
    let _ = thread::Builder::new()
        .name(String::from("live feed"))
        .spawn(move || {
            while !gone.load(Ordering::Relaxed) {
                read(&name, &arriving, &flag, &judged);
                thread::sleep(RETRY);
            }
        });
    Following {
        arrived,
        connected,
        version,
        dropped,
    }
}

/// Reads the pipe until it closes or nobody wants what it reads.
fn read(name: &str, arriving: &Sender<Activity>, connected: &AtomicBool, version: &AtomicU8) {
    // A pipe opens as a file does. There is none while no collector runs.
    let Ok(pipe) = File::open(name) else {
        return;
    };
    connected.store(true, Ordering::Relaxed);
    let mut same = None;
    for line in BufReader::new(pipe).lines() {
        let Ok(line) = line else { break };
        // The first line says which version the rest are.
        let same = *same.get_or_insert_with(|| {
            let behind = super::behind(&line);
            version.store(
                match behind {
                    None => SAME,
                    Some(Behind::Collector) => COLLECTOR_BEHIND,
                    Some(Behind::Reader) => READER_BEHIND,
                },
                Ordering::Relaxed,
            );
            behind.is_none()
        });
        // A feed of another version is read on, to see it close, and not taken from.
        if same
            && let Some(activity) = Activity::parse(&line)
            && arriving.send(activity).is_err()
        {
            break;
        }
    }
    connected.store(false, Ordering::Relaxed);
    version.store(SAME, Ordering::Relaxed);
}
