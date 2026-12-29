//! Prints where each program sent and received how much.

use std::{fmt::Write, path::Path};

use infernal_net::Protocol;
use infernal_store::{ProgramUsage, Totals};

/// How many of a destination's ports are listed before the rest are counted.
const PORTS_SHOWN: usize = 3;

/// Each program, with its destinations under it.
pub fn render(usage: &[ProgramUsage]) -> String {
    if usage.is_empty() {
        return String::from("Nothing left this computer.");
    }
    let mut out = String::new();
    for program in usage {
        let _ = writeln!(
            out,
            "{}  sent {}, received {}",
            file_name(&program.program),
            size(program.total.sent),
            size(program.total.received)
        );
        for (destination, totals) in &program.destinations {
            let _ = writeln!(
                out,
                "    {destination:<48} sent {:>9}  received {:>9}  connections {}  {}",
                size(totals.sent),
                size(totals.received),
                totals.connections,
                ports(totals)
            );
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// The last part of a program's path, which is all of a stand-in such as `System`.
pub fn file_name(program: &str) -> &str {
    Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program)
}

/// The first few ports, as `tcp 443, udp 443`, and how many more there are.
fn ports(totals: &Totals) -> String {
    let mut shown: Vec<String> = totals
        .ports
        .iter()
        .take(PORTS_SHOWN)
        .map(|(protocol, port)| match protocol {
            Protocol::Tcp => format!("tcp {port}"),
            Protocol::Udp => format!("udp {port}"),
        })
        .collect();
    if totals.ports.len() > PORTS_SHOWN {
        shown.push(format!("{} more", totals.ports.len() - PORTS_SHOWN));
    }
    shown.join(", ")
}

/// A byte count in the largest unit that keeps it at one or above.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn totals(sent: u64, received: u64, ports: &[u16]) -> Totals {
        Totals {
            sent,
            received,
            connections: 1,
            ports: ports.iter().map(|port| (Protocol::Tcp, *port)).collect(),
        }
    }

    #[test]
    fn a_program_is_shown_by_its_file_name_above_its_destinations() {
        let usage = [ProgramUsage {
            program: String::from(r"C:\Program Files\App\app.exe"),
            total: totals(2048, 10, &[443]),
            destinations: vec![(String::from("api.example.com"), totals(2048, 10, &[443]))],
        }];
        assert_eq!(
            render(&usage),
            "app.exe  sent 2.0 KB, received 10 B\n    \
             api.example.com                                  \
             sent    2.0 KB  received      10 B  connections 1  tcp 443"
        );
    }

    #[test]
    fn many_ports_are_counted_past_the_first_few() {
        let all = totals(1, 0, &[80, 443, 8080, 8443, 9000]);
        assert_eq!(ports(&all), "tcp 80, tcp 443, tcp 8080, 2 more");
        assert_eq!(
            ports(&Totals {
                ports: BTreeSet::from([(Protocol::Udp, 53)]),
                ..Totals::default()
            }),
            "udp 53"
        );
    }

    #[test]
    fn a_stand_in_for_a_program_is_shown_whole() {
        assert_eq!(file_name("System"), "System");
        assert_eq!(file_name("pid 412"), "pid 412");
    }

    #[test]
    fn nothing_recorded_says_so() {
        assert_eq!(render(&[]), "Nothing left this computer.");
    }

    #[test]
    fn sizes_use_the_largest_fitting_unit() {
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(5 * 1024 * 1024), "5.0 MB");
    }
}
