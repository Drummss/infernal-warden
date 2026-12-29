//! What is happening now: [`Local`] follows the collector's live feed, which the app uses;
//! tests give the window a fixture instead.

use std::time::SystemTime;

use infernal_net::live::Activity;

#[cfg(test)]
pub mod fixture;

/// The feed since it was last asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrived {
    /// Whether a collector is serving the feed.
    pub connected: bool,
    pub activity: Vec<Activity>,
}

/// The collector's live feed. Asked from the window's own thread, which it never holds up.
pub trait Live {
    /// What arrived since the last call.
    fn take(&self) -> Arrived;
    /// The time, which the window counts the feed's last minute back from.
    fn now(&self) -> SystemTime;
}

/// The feed of this computer's collector.
pub struct Local {
    #[cfg(windows)]
    following: infernal_net::live::Following,
}

impl Local {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            following: infernal_net::live::follow(),
        }
    }
}

impl Live for Local {
    #[cfg(windows)]
    fn take(&self) -> Arrived {
        Arrived {
            connected: self.following.connected(),
            activity: self.following.take(),
        }
    }

    #[cfg(not(windows))]
    fn take(&self) -> Arrived {
        Arrived::default()
    }

    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
