//! Facts about this computer. Read when asked for, never polled.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::OnceLock;

use serde::Serialize;

use crate::Result;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub host_name: String,
    /// Addresses other devices on the same network can use.
    pub addresses: Vec<String>,
}

/// IPv4 addresses of this device on its networks.
pub fn addresses() -> Vec<Ipv4Addr> {
    let mut found: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "network interfaces could not be read");
            Vec::new()
        })
        .into_iter()
        .filter(|i| !i.is_loopback() && !i.is_link_local())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

pub fn info() -> SystemInfo {
    let addresses = addresses().iter().map(Ipv4Addr::to_string).collect();
    let os = os_name();
    SystemInfo {
        os,
        host_name: default_device_name(),
        addresses,
    }
}

static DESCRIBED: OnceLock<(String, String)> = OnceLock::new();

/// Name and system of this device where they cannot be read from here, as on
/// Android. Call before the database is opened; later calls change nothing.
pub fn describe(name: &str, os: &str) {
    let max = crate::settings::DEVICE_NAME_MAX;
    let described = (
        crate::text::clean_label(name, max),
        crate::text::clean_label(os, 60),
    );
    let _ = DESCRIBED.set(described);
}

pub(crate) fn os_name() -> String {
    if let Some((_, os)) = DESCRIBED.get() {
        return os.clone();
    }
    // Linux distributions write their own readable name.
    if let Some(name) = std::fs::read_to_string("/etc/os-release")
        .ok()
        .as_deref()
        .and_then(pretty_name)
    {
        return name;
    }
    let os = os_info::get();
    match os.version() {
        os_info::Version::Unknown => os.os_type().to_string(),
        // Windows 11 still reports version 10; the edition has the real name.
        _ if os.os_type() == os_info::Type::Windows => {
            os.edition().unwrap_or("Windows").to_string()
        }
        version => format!("{} {version}", os.os_type()),
    }
}

fn pretty_name(os_release: &str) -> Option<String> {
    let line = os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
    let name = crate::text::clean_label(line.trim().trim_matches(['"', '\'']), 60);
    (!name.is_empty()).then_some(name)
}

pub(crate) fn default_device_name() -> String {
    if let Some((name, _)) = DESCRIBED.get().filter(|(name, _)| !name.is_empty()) {
        return name.clone();
    }
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    let name = crate::text::clean_label(&host, crate::settings::DEVICE_NAME_MAX);
    if name.is_empty() {
        "TekaDrop".into()
    } else {
        name
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub free_bytes: u64,
    pub total_bytes: u64,
}

/// Room left on the disk that holds `folder`.
pub fn disk(folder: &Path) -> Result<Disk> {
    Ok(Disk {
        free_bytes: fs4::available_space(folder)?,
        total_bytes: fs4::total_space(folder)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_of_a_linux_system() {
        assert_eq!(
            pretty_name("ID=x\nPRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\n").as_deref(),
            Some("Ubuntu 24.04.5 LTS")
        );
        assert_eq!(pretty_name("ID=x\n"), None);
    }

    #[test]
    fn free_space_is_never_more_than_the_disk() {
        let disk = disk(&std::env::temp_dir()).unwrap();
        assert!(disk.total_bytes > 0 && disk.free_bytes <= disk.total_bytes);
    }
}
