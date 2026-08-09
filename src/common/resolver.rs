//! Hostname resolution through the platform resolver.

use core::net::IpAddr;
use std::net::ToSocketAddrs;

use std::vec::Vec;

use crate::{ErrorKind, OrtResult, ort_err, ort_error};

pub fn resolve(host: &str) -> OrtResult<Vec<IpAddr>> {
    let addresses = (host, 443)
        .to_socket_addrs()
        .map_err(|err| ort_err(ErrorKind::DnsResolveFailed, err.to_string().into()))?;
    let ips: Vec<IpAddr> = addresses.map(|addr| addr.ip()).collect();
    if ips.is_empty() {
        Err(ort_error(
            ErrorKind::DnsResolveFailed,
            "system resolver returned no addresses",
        ))
    } else {
        Ok(ips)
    }
}
