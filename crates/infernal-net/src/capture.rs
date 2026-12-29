//! The trace session that the events come from.

use std::{
    net::{IpAddr, SocketAddr},
    sync::mpsc::Sender,
    time::SystemTime,
};

use anyhow::{Context, Result};
use ferrisetw::{
    EventRecord, parser::Parser, provider::Provider, schema_locator::SchemaLocator,
    trace::UserTrace,
};

use crate::{
    dns,
    event::{self, Action, Event, Launch, Lookup, Protocol, Traffic},
    process::Volumes,
};

/// Windows keeps a session by name, and one whose owner died without stopping it stays.
/// Starting under the same name replaces it.
const SESSION: &str = "infernal-supervisor";
/// Microsoft-Windows-Kernel-Network: connections, sends and receives, with the process.
const KERNEL_NETWORK: u128 = 0x7dd42a49_5329_4832_8dfd_43d979153a88;
/// Microsoft-Windows-DNS-Client: lookups, reported from inside the process that asked.
const DNS_CLIENT: u128 = 0x1c95126e_7eea_49a9_a3fe_a378b03ddb4d;
/// A DNS query that finished, with its results.
const QUERY_COMPLETED: u16 = 3008;
/// Microsoft-Windows-Kernel-Process: processes, threads and images coming and going.
const KERNEL_PROCESS: u128 = 0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716;
/// The provider's keyword for processes alone, which leaves out its far more frequent
/// thread and image events.
const PROCESSES: u64 = 0x10;
const PROCESS_START: u16 = 1;

/// A running capture. Dropping it stops the session.
pub struct Capture {
    _trace: UserTrace,
}

impl Capture {
    /// Starts sending what programs do on the network to `events`, until dropped.
    /// Fails without administrator rights.
    pub fn start(events: Sender<Event>) -> Result<Self> {
        let network = {
            let events = events.clone();
            Provider::by_guid(KERNEL_NETWORK)
                .add_callback(move |record: &EventRecord, schemas: &SchemaLocator| {
                    if let Some(traffic) = traffic(record, schemas) {
                        // The receiver going away means the capture is being dropped.
                        let _ = events.send(Event::Traffic(traffic));
                    }
                })
                .build()
        };
        let lookups = {
            let events = events.clone();
            Provider::by_guid(DNS_CLIENT)
                .add_callback(move |record: &EventRecord, schemas: &SchemaLocator| {
                    if let Some(lookup) = lookup(record, schemas) {
                        let _ = events.send(Event::Lookup(lookup));
                    }
                })
                .build()
        };
        // Events arrive up to a second late, by when a short-lived process is gone and
        // can't be asked what it was. Its start names its executable.
        let volumes = Volumes::mounted();
        let launches = Provider::by_guid(KERNEL_PROCESS)
            .any(PROCESSES)
            .add_callback(move |record: &EventRecord, schemas: &SchemaLocator| {
                if let Some(launch) = launch(record, schemas, &volumes) {
                    let _ = events.send(Event::Launch(launch));
                }
            })
            .build();
        let trace = UserTrace::new()
            .named(String::from(SESSION))
            .stop_if_exist(true)
            .enable(network)
            .enable(lookups)
            .enable(launches)
            .start_and_process()
            .map_err(|error| anyhow::anyhow!("{error:?}"))
            .context("starting the trace session, which needs administrator rights")?;
        Ok(Self { _trace: trace })
    }
}

fn traffic(record: &EventRecord, schemas: &SchemaLocator) -> Option<Traffic> {
    let (protocol, action) = event::kind(record.event_id())?;
    let schema = schemas.event_schema(record).ok()?;
    let parser = Parser::create(record, &schema);
    // The event's own header names whichever process the kernel happened to be running
    // in, so the socket's owner comes from the payload.
    let pid: u32 = parser.try_parse("PID").ok()?;
    let bytes: u32 = parser.try_parse("size").unwrap_or(0);
    let end = |address: &str, port: &str| -> Option<SocketAddr> {
        let address: IpAddr = parser.try_parse(address).ok()?;
        let port: u16 = parser.try_parse(port).ok()?;
        // Ports are in network byte order.
        Some(SocketAddr::new(address.to_canonical(), u16::from_be(port)))
    };
    let (source, destination) = (end("saddr", "sport")?, end("daddr", "dport")?);
    let (local, remote) = ends(protocol, action, source, destination);
    Some(Traffic {
        at: SystemTime::now(),
        pid,
        protocol,
        action,
        local,
        remote,
        bytes: u64::from(bytes),
    })
}

fn launch(record: &EventRecord, schemas: &SchemaLocator, volumes: &Volumes) -> Option<Launch> {
    if record.event_id() != PROCESS_START {
        return None;
    }
    let schema = schemas.event_schema(record).ok()?;
    let parser = Parser::create(record, &schema);
    // The header names the process that started this one.
    let pid: u32 = parser.try_parse("ProcessID").ok()?;
    let image: String = parser.try_parse("ImageName").ok()?;
    Some(Launch {
        at: SystemTime::now(),
        pid,
        program: volumes.path(&image),
    })
}

/// This computer's end and the other one, from an event's source and destination. TCP
/// events describe the connection, whose source is always this computer. UDP has no
/// connection, so its events describe the packet, and a received one came from the
/// other end.
fn ends(
    protocol: Protocol,
    action: Action,
    source: SocketAddr,
    destination: SocketAddr,
) -> (SocketAddr, SocketAddr) {
    match (protocol, action) {
        (Protocol::Udp, Action::Received) => (destination, source),
        _ => (source, destination),
    }
}

fn lookup(record: &EventRecord, schemas: &SchemaLocator) -> Option<Lookup> {
    if record.event_id() != QUERY_COMPLETED {
        return None;
    }
    let schema = schemas.event_schema(record).ok()?;
    let parser = Parser::create(record, &schema);
    let name: String = parser.try_parse("QueryName").ok()?;
    let results: String = parser.try_parse("QueryResults").ok()?;
    let addresses = dns::addresses(&results);
    if name.is_empty() || addresses.is_empty() {
        return None;
    }
    Some(Lookup {
        at: SystemTime::now(),
        pid: record.process_id(),
        name,
        addresses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_received_udp_packet_came_from_the_other_end() {
        let here: SocketAddr = "192.168.1.30:50000".parse().unwrap();
        let there: SocketAddr = "93.184.216.34:443".parse().unwrap();
        assert_eq!(
            ends(Protocol::Udp, Action::Received, there, here),
            (here, there)
        );
        assert_eq!(
            ends(Protocol::Udp, Action::Sent, here, there),
            (here, there)
        );
        assert_eq!(
            ends(Protocol::Tcp, Action::Received, here, there),
            (here, there)
        );
    }
}
