//! Turns stored rows into what each program exchanged with each destination.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    net::IpAddr,
    time::SystemTime,
};

use infernal_net::Protocol;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub sent: u64,
    pub received: u64,
    /// Connections opened, in either direction.
    pub connections: u64,
    /// The other end's ports.
    pub ports: BTreeSet<(Protocol, u16)>,
}

impl Totals {
    fn add(&mut self, other: &Totals) {
        self.sent += other.sent;
        self.received += other.received;
        self.connections += other.connections;
        self.ports.extend(&other.ports);
    }
}

/// One program's traffic over a period.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramUsage {
    /// The path of its executable.
    pub program: String,
    pub total: Totals,
    /// Each destination, most sent first: a name where its address was looked up under
    /// one, or else the address. Addresses that share a name are one destination.
    pub destinations: Vec<(String, Totals)>,
}

/// The first time a program exchanged anything with a destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// The path of the program's executable.
    pub program: String,
    /// A name, or an address never looked up under one.
    pub destination: String,
    /// When, to the minute.
    pub at: SystemTime,
    /// Whether this was also the first time the program used the network at all.
    pub new_program: bool,
}

/// One program's totals with one remote end.
pub(crate) struct Row {
    pub program: String,
    pub address: IpAddr,
    pub protocol: Protocol,
    pub port: u16,
    pub sent: u64,
    pub received: u64,
    pub connections: u64,
}

/// The programs in `rows`, most sent first, with addresses called by their `names`.
pub(crate) fn fold(rows: Vec<Row>, names: &HashMap<IpAddr, String>) -> Vec<ProgramUsage> {
    let mut programs: BTreeMap<String, BTreeMap<String, Totals>> = BTreeMap::new();
    for row in rows {
        let destination = match names.get(&row.address) {
            Some(name) => name.clone(),
            None => row.address.to_string(),
        };
        programs
            .entry(row.program)
            .or_default()
            .entry(destination)
            .or_default()
            .add(&Totals {
                sent: row.sent,
                received: row.received,
                connections: row.connections,
                ports: BTreeSet::from([(row.protocol, row.port)]),
            });
    }
    let mut usage: Vec<ProgramUsage> = programs
        .into_iter()
        .map(|(program, destinations)| {
            let mut total = Totals::default();
            let mut destinations: Vec<_> = destinations.into_iter().collect();
            for (_, totals) in &destinations {
                total.add(totals);
            }
            destinations.sort_by(|a, b| b.1.sent.cmp(&a.1.sent).then(a.0.cmp(&b.0)));
            ProgramUsage {
                program,
                total,
                destinations,
            }
        })
        .collect();
    usage.sort_by(|a, b| {
        b.total
            .sent
            .cmp(&a.total.sent)
            .then(a.program.cmp(&b.program))
    });
    usage
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(program: &str, address: &str, port: u16, sent: u64) -> Row {
        Row {
            program: program.to_owned(),
            address: address.parse().unwrap(),
            protocol: Protocol::Tcp,
            port,
            sent,
            received: 0,
            connections: 0,
        }
    }

    #[test]
    fn addresses_with_one_name_are_one_destination() {
        let names = HashMap::from([
            ("1.1.1.1".parse().unwrap(), String::from("api.example.com")),
            ("2.2.2.2".parse().unwrap(), String::from("api.example.com")),
        ]);
        let usage = fold(
            vec![
                row("app", "1.1.1.1", 443, 1000),
                row("app", "2.2.2.2", 80, 24),
            ],
            &names,
        );
        assert_eq!(usage.len(), 1);
        let (destination, totals) = &usage[0].destinations[0];
        assert_eq!(destination, "api.example.com");
        assert_eq!(totals.sent, 1024);
        assert_eq!(
            totals.ports,
            BTreeSet::from([(Protocol::Tcp, 80), (Protocol::Tcp, 443)])
        );
    }

    #[test]
    fn programs_and_destinations_are_ordered_by_what_they_sent() {
        let usage = fold(
            vec![
                row("quiet", "1.1.1.1", 443, 1),
                row("loud", "1.1.1.1", 443, 10),
                row("loud", "2.2.2.2", 443, 500),
            ],
            &HashMap::new(),
        );
        assert_eq!(usage[0].program, "loud");
        assert_eq!(usage[0].total.sent, 510);
        assert_eq!(usage[0].destinations[0].0, "2.2.2.2");
        assert_eq!(usage[0].destinations[1].0, "1.1.1.1");
        assert_eq!(usage[1].program, "quiet");
    }
}
