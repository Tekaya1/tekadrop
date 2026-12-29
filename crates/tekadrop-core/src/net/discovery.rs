//! Finding devices on the local network with mDNS. What is announced is a
//! hint for the list on screen; it is never proof of anything.

use std::net::SocketAddr;

use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};

use super::identity::is_fingerprint;
use super::wire::Profile;
use crate::{Error, Result};

const SERVICE: &str = "_tekadrop._udp.local.";

#[derive(Debug, Clone)]
pub struct Found {
    pub fingerprint: String,
    pub profile: Profile,
    pub addresses: Vec<SocketAddr>,
}

pub enum Change {
    Found(Found),
    /// The fingerprint's first 32 characters: the announced name.
    Lost(String),
}

pub struct Discovery {
    daemon: ServiceDaemon,
    instance: String,
    port: u16,
}

fn failed(error: mdns_sd::Error) -> Error {
    Error::Network(error.to_string())
}

impl Discovery {
    /// Starts looking. `on_change` runs on a task of its own.
    pub fn start(
        fingerprint: &str,
        port: u16,
        on_change: impl Fn(Change) + Send + 'static,
    ) -> Result<Self> {
        let daemon = ServiceDaemon::new().map_err(failed)?;
        // The connection uses IPv4, so asking over IPv6 as well is noise.
        daemon.disable_interface(IfKind::IPv6).map_err(failed)?;
        let events = daemon.browse(SERVICE).map_err(failed)?;
        let own = fingerprint.to_string();
        tokio::spawn(async move {
            while let Ok(event) = events.recv_async().await {
                match event {
                    ServiceEvent::ServiceResolved(service) => {
                        let text =
                            |key: &str| service.get_property_val_str(key).unwrap_or("").to_string();
                        let fingerprint = text("id");
                        if !is_fingerprint(&fingerprint) || fingerprint == own {
                            continue;
                        }
                        let mut addresses: Vec<SocketAddr> = service
                            .get_addresses_v4()
                            .into_iter()
                            .map(|ip| SocketAddr::from((ip, service.get_port())))
                            .collect();
                        addresses.sort();
                        addresses.truncate(8);
                        let profile = Profile {
                            name: text("name"),
                            os: text("os"),
                            color: text("color"),
                            version: text("v"),
                            features: Vec::new(),
                        };
                        on_change(Change::Found(Found {
                            fingerprint,
                            profile: profile.cleaned(),
                            addresses,
                        }));
                    }
                    ServiceEvent::ServiceRemoved(_, full_name) => {
                        on_change(Change::Lost(
                            full_name.split('.').next().unwrap_or("").to_string(),
                        ));
                    }
                    _ => {}
                }
            }
        });
        Ok(Self {
            daemon,
            instance: fingerprint[..32].to_string(),
            port,
        })
    }

    /// Announces this device, or updates what is announced.
    pub fn announce(&self, fingerprint: &str, profile: &Profile) -> Result<()> {
        let properties = [
            ("id", fingerprint),
            ("name", &profile.name),
            ("os", &profile.os),
            ("color", &profile.color),
            ("v", &profile.version),
        ];
        let host = format!("tekadrop-{}.local.", &self.instance[..16]);
        let service = ServiceInfo::new(
            SERVICE,
            &self.instance,
            &host,
            "",
            self.port,
            &properties[..],
        )
        .map_err(failed)?
        .enable_addr_auto();
        self.daemon.register(service).map_err(failed)
    }

    pub fn hide(&self) {
        // Fails only when nothing was announced.
        let _ = self
            .daemon
            .unregister(&format!("{}.{SERVICE}", self.instance));
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.hide();
        let _ = self.daemon.shutdown();
    }
}
