//! What a capture reports.

use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    time::SystemTime,
};

/// Something a program did on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Traffic(Traffic),
    Lookup(Lookup),
    Launch(Launch),
}

/// One connection, send or receive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traffic {
    pub at: SystemTime,
    /// The process whose socket this is.
    pub pid: u32,
    pub protocol: Protocol,
    pub action: Action,
    /// This computer's end.
    pub local: SocketAddr,
    /// The other end.
    pub remote: SocketAddr,
    /// The payload's size; zero for a connection being made.
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    Tcp,
    Udp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// This computer opened the connection.
    Connected,
    /// The other end opened it.
    Accepted,
    Sent,
    Received,
}

/// A DNS lookup that came back with addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    pub at: SystemTime,
    /// The process that asked.
    pub pid: u32,
    pub name: String,
    pub addresses: Vec<IpAddr>,
}

/// A process starting. Its ID is its own from here until it exits, whatever process had
/// the ID before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub at: SystemTime,
    pub pid: u32,
    /// The executable it runs.
    pub program: PathBuf,
}

/// What an event of the kernel's network provider reports, by its number in the
/// provider's manifest. `None` for those not kept: disconnects, retransmissions,
/// failures, and the copies the stack makes on a program's behalf.
pub(crate) fn kind(event_id: u16) -> Option<(Protocol, Action)> {
    // Each IPv6 event is its IPv4 twin plus 16.
    let v4 = match event_id {
        26..=31 | 58..=59 => event_id - 16,
        other => other,
    };
    Some(match v4 {
        10 => (Protocol::Tcp, Action::Sent),
        11 => (Protocol::Tcp, Action::Received),
        12 => (Protocol::Tcp, Action::Connected),
        15 => (Protocol::Tcp, Action::Accepted),
        42 => (Protocol::Udp, Action::Sent),
        43 => (Protocol::Udp, Action::Received),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv6_events_mean_what_their_ipv4_twins_do() {
        assert_eq!(kind(10), Some((Protocol::Tcp, Action::Sent)));
        assert_eq!(kind(26), kind(10));
        assert_eq!(kind(27), kind(11));
        assert_eq!(kind(28), kind(12));
        assert_eq!(kind(31), kind(15));
        assert_eq!(kind(58), kind(42));
        assert_eq!(kind(59), Some((Protocol::Udp, Action::Received)));
    }

    #[test]
    fn disconnects_and_retransmissions_are_not_kept() {
        for id in [13, 14, 16, 17, 18, 29, 30, 49] {
            assert_eq!(kind(id), None, "event {id}");
        }
    }
}
