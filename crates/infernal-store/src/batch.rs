//! What the collector gathers between writes.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
};

use infernal_net::{Action, Lookup, Protocol, Traffic};

use crate::seconds;

/// Traffic and lookups added up in memory, to write in one transaction.
#[derive(Default)]
pub struct Batch {
    pub(crate) flows: HashMap<Flow, Counts>,
    /// When each name was last resolved to each address, in seconds since 1970.
    pub(crate) names: HashMap<(IpAddr, String), i64>,
}

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Flow {
    pub minute: i64,
    pub program: String,
    pub protocol: Protocol,
    pub remote: SocketAddr,
}

#[derive(Default)]
pub(crate) struct Counts {
    pub sent: u64,
    pub received: u64,
    pub connections: u64,
}

impl Batch {
    /// Counts `traffic` towards `program`, the path of its executable.
    pub fn record(&mut self, program: &str, traffic: &Traffic) {
        let counts = self
            .flows
            .entry(Flow {
                minute: seconds(traffic.at) / 60,
                program: program.to_owned(),
                protocol: traffic.protocol,
                remote: traffic.remote,
            })
            .or_default();
        match traffic.action {
            Action::Connected | Action::Accepted => counts.connections += 1,
            Action::Sent => counts.sent += traffic.bytes,
            Action::Received => counts.received += traffic.bytes,
        }
    }

    pub fn learn(&mut self, lookup: &Lookup) {
        let at = seconds(lookup.at);
        for address in &lookup.addresses {
            let seen = self
                .names
                .entry((*address, lookup.name.clone()))
                .or_insert(at);
            *seen = at.max(*seen);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.flows.is_empty() && self.names.is_empty()
    }
}
