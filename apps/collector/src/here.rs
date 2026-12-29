//! Tells traffic that leaves this computer from traffic that doesn't.

use std::{collections::HashSet, net::IpAddr};

use infernal_net::{Action, Traffic};

/// This computer's own addresses, learned from what it sends.
///
/// A program that sends to a group of computers on the local network, as device discovery
/// does, is handed a copy of its own packet, which arrives as traffic from one of this
/// computer's addresses.
#[derive(Default)]
pub struct Here {
    own: HashSet<IpAddr>,
}

impl Here {
    /// Whether `traffic` never left this computer, or came back to it from itself.
    pub fn stays(&mut self, traffic: &Traffic) -> bool {
        // Only what this computer sent is sure to have its own address as the local
        // end: a received packet's can be the group it was sent to.
        let local = traffic.local.ip();
        if matches!(traffic.action, Action::Sent | Action::Connected) && !local.is_unspecified() {
            self.own.insert(local);
        }
        let remote = traffic.remote.ip();
        remote.is_loopback() || remote.is_unspecified() || self.own.contains(&remote)
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use infernal_net::Protocol;

    use super::*;

    fn traffic(action: Action, local: &str, remote: &str) -> Traffic {
        Traffic {
            at: SystemTime::UNIX_EPOCH,
            pid: 1,
            protocol: Protocol::Udp,
            action,
            local: local.parse().unwrap(),
            remote: remote.parse().unwrap(),
            bytes: 1,
        }
    }

    #[test]
    fn a_copy_of_what_this_computer_sent_to_a_group_stays() {
        let mut here = Here::default();
        let sent = traffic(Action::Sent, "192.168.1.30:58152", "239.255.255.250:1900");
        assert!(!here.stays(&sent));
        let copy = traffic(
            Action::Received,
            "239.255.255.250:1900",
            "192.168.1.30:58152",
        );
        assert!(here.stays(&copy));
    }

    #[test]
    fn an_answer_from_another_computer_does_not() {
        let mut here = Here::default();
        here.stays(&traffic(
            Action::Sent,
            "192.168.1.30:58152",
            "239.255.255.250:1900",
        ));
        let answer = traffic(Action::Received, "192.168.1.30:58152", "192.168.1.2:1900");
        assert!(!here.stays(&answer));
    }

    #[test]
    fn a_group_that_packets_arrive_for_is_not_taken_for_this_computer() {
        let mut here = Here::default();
        here.stays(&traffic(
            Action::Received,
            "239.255.255.250:1900",
            "192.168.1.2:1900",
        ));
        let sent = traffic(Action::Sent, "0.0.0.0:5000", "239.255.255.250:1900");
        assert!(!here.stays(&sent));
    }

    #[test]
    fn loopback_stays() {
        let mut here = Here::default();
        assert!(here.stays(&traffic(Action::Sent, "127.0.0.1:1", "127.0.0.1:2")));
        assert!(here.stays(&traffic(Action::Sent, "[::1]:1", "[::1]:2")));
    }
}
