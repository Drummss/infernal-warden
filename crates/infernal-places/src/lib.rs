//! Tells which country and network an address belongs to.
//!
//! The answers come from two databases kept on this computer, so looking an address up
//! tells nobody. They are DB-IP's free ones, "IP to Country Lite" and "IP to ASN Lite",
//! which DB-IP publishes each month under the Creative Commons Attribution 4.0 licence.
//! [`download`] fetches them, which is the only time anything here uses the network, and
//! only when asked to.

#[cfg(windows)]
mod download;

use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result};
use maxminddb::{Reader, path};

#[cfg(windows)]
pub use download::download;

/// Who the databases are from, which their licence asks to be said wherever they are used.
pub const CREDIT: &str = "IP geolocation by DB-IP (db-ip.com), CC BY 4.0";

/// The database of countries, in the folder.
const COUNTRIES: &str = "country.mmdb";
/// The database of networks, in the folder.
const NETWORKS: &str = "network.mmdb";

/// What is known of where an address is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The country's two-letter code, such as `DE`.
    pub code: Option<String>,
    /// The country's name in English.
    pub country: Option<String>,
    /// The organisation whose network the address is in.
    pub network: Option<String>,
    /// Whether the address is one that never leaves the local network, which no database
    /// places.
    pub local: bool,
}

impl Place {
    /// Whether anything is known.
    pub fn is_known(&self) -> bool {
        self.local || self.code.is_some() || self.network.is_some()
    }

    /// One short line, such as `DE · Hetzner Online GmbH`.
    pub fn short(&self) -> String {
        self.line(self.code.as_deref())
    }

    /// One line with the country's name, such as `Germany · Hetzner Online GmbH`.
    pub fn long(&self) -> String {
        self.line(self.country.as_deref().or(self.code.as_deref()))
    }

    fn line(&self, country: Option<&str>) -> String {
        if self.local {
            return String::from("Local network");
        }
        match (country, self.network.as_deref()) {
            (Some(country), Some(network)) => format!("{country} · {network}"),
            (Some(one), None) | (None, Some(one)) => one.to_owned(),
            (None, None) => String::new(),
        }
    }
}

/// The folder the databases are kept in, for the person signed in.
pub fn default_folder() -> Result<PathBuf> {
    let data = std::env::var_os("LOCALAPPDATA").context("Windows names no folder for app data")?;
    Ok(PathBuf::from(data)
        .join("Infernal Supervisor")
        .join("places"))
}

/// What the folder holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub folder: PathBuf,
    /// When the databases were fetched, if both are there.
    pub fetched: Option<SystemTime>,
    /// How much room they take.
    pub bytes: u64,
}

/// What `folder` holds, which may be nothing.
pub fn status(folder: &Path) -> Status {
    let files: Vec<std::fs::Metadata> = [COUNTRIES, NETWORKS]
        .iter()
        .filter_map(|file| std::fs::metadata(folder.join(file)).ok())
        .collect();
    Status {
        folder: folder.to_path_buf(),
        fetched: (files.len() == 2)
            .then(|| files.iter().filter_map(|file| file.modified().ok()).min())
            .flatten(),
        bytes: files.iter().map(std::fs::Metadata::len).sum(),
    }
}

/// The databases, read into memory.
pub struct Places {
    countries: Option<Reader<Vec<u8>>>,
    networks: Option<Reader<Vec<u8>>>,
}

impl Places {
    /// Reads the databases in `folder`. `None` if it holds neither.
    pub fn open(folder: &Path) -> Result<Option<Self>> {
        let read = |file: &str| -> Result<Option<Reader<Vec<u8>>>> {
            let path = folder.join(file);
            if !path.is_file() {
                return Ok(None);
            }
            Reader::open_readfile(&path)
                .map(Some)
                .with_context(|| format!("Cannot read {}", path.display()))
        };
        let places = Self {
            countries: read(COUNTRIES)?,
            networks: read(NETWORKS)?,
        };
        Ok((places.countries.is_some() || places.networks.is_some()).then_some(places))
    }

    /// What is known of where `address` is. An address the databases don't have, or
    /// can't be read for, comes back with nothing known.
    pub fn lookup(&self, address: IpAddr) -> Place {
        if stays_local(address) {
            return Place {
                local: true,
                ..Place::default()
            };
        }
        let text = |reader: &Option<Reader<Vec<u8>>>, path: &[maxminddb::PathElement<'_>]| {
            let found = reader.as_ref()?.lookup(address).ok()?;
            found
                .decode_path::<&str>(path)
                .ok()
                .flatten()
                .map(str::to_owned)
        };
        Place {
            code: text(&self.countries, &path!["country", "iso_code"]),
            country: text(&self.countries, &path!["country", "names", "en"]),
            network: text(&self.networks, &path!["autonomous_system_organization"]),
            local: false,
        }
    }
}

/// Whether `address` is one that routers don't pass on to the internet: private,
/// link-local, loopback, or meant for a group on the local network.
fn stays_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_multicast()
                || address.is_broadcast()
                || address.is_unspecified()
        }
        IpAddr::V6(address) => {
            address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || address.is_unique_local()
                || address.is_unicast_link_local()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_on_the_local_network_is_placed_without_a_database() {
        for address in [
            "192.168.1.1",
            "10.0.0.7",
            "239.255.255.250",
            "fe80::1",
            "fd00::2",
        ] {
            assert!(stays_local(address.parse().unwrap()), "{address}");
        }
        for address in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(!stays_local(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn a_place_is_written_short_and_long() {
        let place = Place {
            code: Some(String::from("DE")),
            country: Some(String::from("Germany")),
            network: Some(String::from("Example Hosting GmbH")),
            local: false,
        };
        assert_eq!(place.short(), "DE · Example Hosting GmbH");
        assert_eq!(place.long(), "Germany · Example Hosting GmbH");
        assert!(place.is_known());
        let local = Place {
            local: true,
            ..Place::default()
        };
        assert_eq!(local.short(), "Local network");
        assert!(!Place::default().is_known());
        assert_eq!(Place::default().short(), "");
    }

    #[test]
    fn an_empty_folder_holds_no_databases() {
        let folder = tempfile::tempdir().unwrap();
        assert!(Places::open(folder.path()).unwrap().is_none());
        let status = status(folder.path());
        assert_eq!(status.fetched, None);
        assert_eq!(status.bytes, 0);
    }

    /// Reads the real databases, which are too large to keep with the code: put them in
    /// `target/places` as `country.mmdb` and `network.mmdb` and run with `--ignored`.
    #[test]
    #[ignore = "needs the downloaded databases"]
    fn the_real_databases_place_a_well_known_address() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/places");
        let places = Places::open(&folder).unwrap().expect("the databases");
        let place = places.lookup("1.1.1.1".parse().unwrap());
        assert!(place.code.is_some(), "{place:?}");
        assert!(place.country.is_some(), "{place:?}");
        assert!(
            place
                .network
                .as_deref()
                .is_some_and(|network| network.contains("Cloudflare")),
            "{place:?}"
        );
        assert!(places.lookup("192.168.1.1".parse().unwrap()).local);
        assert!(status(&folder).fetched.is_some());
    }
}
