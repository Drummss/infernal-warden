//! How sizes, programs and ports read in the window.

use std::{path::Path, time::Duration};

use infernal_net::Protocol;

/// A byte count in the largest unit that keeps it at one or above.
pub fn size(bytes: u64) -> String {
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

/// The last part of a program's path, which is all of a stand-in such as `System`.
pub fn name(program: &str) -> &str {
    Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program)
}

/// The file a program ran from: its path without the services a service host is named
/// with. `None` for a stand-in such as `System`, which has no file.
pub fn file(program: &str) -> Option<&str> {
    let path = match program.split_once(" [") {
        Some((path, services)) if services.ends_with(']') => path,
        _ => program,
    };
    (path.contains(":\\") || path.starts_with(r"\\")).then_some(path)
}

/// A port with its protocol, as `tcp 443`.
pub fn port(protocol: Protocol, port: u16) -> String {
    match protocol {
        Protocol::Tcp => format!("tcp {port}"),
        Protocol::Udp => format!("udp {port}"),
    }
}

/// How long ago something happened, to the largest whole unit.
pub fn ago(since: Duration) -> String {
    let minutes = since.as_secs() / 60;
    match minutes {
        0 => String::from("just now"),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_use_the_largest_fitting_unit() {
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn a_program_is_called_by_its_file_name() {
        assert_eq!(name(r"C:\Program Files\App\app.exe"), "app.exe");
        assert_eq!(name("System"), "System");
        assert_eq!(name("pid 412"), "pid 412");
    }

    #[test]
    fn a_program_s_file_leaves_out_the_services_it_hosts() {
        let host = r"C:\Windows\System32\svchost.exe";
        assert_eq!(file(&format!("{host} [Dhcp, Dnscache]")), Some(host));
        assert_eq!(file(host), Some(host));
        assert_eq!(
            file(r"\\server\share\app.exe"),
            Some(r"\\server\share\app.exe")
        );
        assert_eq!(file("System"), None);
        assert_eq!(file("pid 412"), None);
    }

    #[test]
    fn how_long_ago_uses_the_largest_whole_unit() {
        let minutes = |count: u64| Duration::from_secs(count * 60);
        assert_eq!(ago(Duration::from_secs(59)), "just now");
        assert_eq!(ago(minutes(59)), "59 min ago");
        assert_eq!(ago(minutes(60)), "1 h ago");
        assert_eq!(ago(minutes(23 * 60 + 59)), "23 h ago");
        assert_eq!(ago(minutes(3 * 24 * 60)), "3 d ago");
    }

    #[test]
    fn a_port_says_its_protocol() {
        assert_eq!(port(Protocol::Tcp, 443), "tcp 443");
        assert_eq!(port(Protocol::Udp, 53), "udp 53");
    }
}
