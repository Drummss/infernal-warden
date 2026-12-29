//! Reads the answers out of a DNS client event.

use std::net::IpAddr;

/// The addresses in a completed query's results, which Windows writes as one string:
/// `type:   5 cdn.example.net;::ffff:93.184.216.34;2606:2800::1;`. Records that aren't
/// addresses carry a `type:` prefix, and IPv4 addresses are written as IPv6-mapped ones.
pub(crate) fn addresses(results: &str) -> Vec<IpAddr> {
    let mut found = Vec::new();
    for part in results.split(';') {
        let Ok(address) = part.trim().parse::<IpAddr>() else {
            continue;
        };
        let address = address.to_canonical();
        if !found.contains(&address) {
            found.push(address);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn mapped_addresses_come_out_as_ipv4() {
        assert_eq!(
            addresses("::ffff:93.184.216.34;2606:2800::1;"),
            [ip("93.184.216.34"), ip("2606:2800::1")]
        );
    }

    #[test]
    fn other_records_are_skipped() {
        assert_eq!(
            addresses("type:   5 cdn.example.net;::ffff:10.0.0.1;10.0.0.1;"),
            [ip("10.0.0.1")]
        );
    }

    #[test]
    fn a_failed_query_has_none() {
        assert!(addresses("").is_empty());
    }
}
