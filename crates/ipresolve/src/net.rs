//! Resolve-then-check helpers (feature `std`).
//!
//! [`resolve`] returns socket addresses that passed the policy. Connect to
//! those, not to the host string again: a second lookup could return a
//! different address (DNS rebinding).

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;
use std::vec::Vec;

use crate::{Interfaces, Policy, Reason, Verdict, check, check_ip};

/// Why [`resolve`] or [`connect`] refused.
#[derive(Debug)]
pub enum Error {
    /// [`check`] blocked the host string itself.
    Blocked(Reason),
    /// DNS returned an address the policy blocks.
    BlockedAddress(IpAddr, Reason),
    /// Resolution or connection failed.
    Io(io::Error),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Blocked(r) => write!(f, "blocked host: {r:?}"),
            Error::BlockedAddress(ip, r) => write!(f, "host resolves to blocked address {ip}: {r:?}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

/// Check `host`, resolve it with the system resolver if it is a name, check
/// every address, and return them with `port`. If any resolved address is
/// blocked, the whole host is refused (an attacker who controls DNS chooses
/// which address a client tries first).
pub fn resolve(host: &str, port: u16, policy: &Policy) -> Result<Vec<SocketAddr>, Error> {
    match check(host.as_bytes(), policy) {
        Verdict::Allow(ip) => {
            // Keep the scope id of an allowed IPv6 literal such as `fe80::1%eth0`.
            let scope = match crate::Libc::Glibc.getaddrinfo(host.as_bytes(), crate::Hints::default(), &SystemInterfaces) {
                crate::Gai::Addr(a) if a.ip == ip => a.scope_id,
                _ => 0,
            };
            Ok(std::vec![match ip {
                IpAddr::V6(v6) => SocketAddr::V6(std::net::SocketAddrV6::new(v6, port, 0, scope)),
                v4 => SocketAddr::new(v4, port),
            }])
        }
        Verdict::Block(r) => Err(Error::Blocked(r)),
        Verdict::Resolve => {
            let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
            if addrs.is_empty() {
                return Err(Error::Io(io::Error::new(io::ErrorKind::NotFound, "no addresses")));
            }
            for a in &addrs {
                if let Err(r) = check_ip(a.ip(), policy) {
                    return Err(Error::BlockedAddress(a.ip(), r));
                }
            }
            Ok(addrs)
        }
    }
}

/// [`resolve`], then connect to the first vetted address that answers.
pub fn connect(host: &str, port: u16, policy: &Policy, timeout: Option<Duration>) -> Result<TcpStream, Error> {
    let addrs = resolve(host, port, policy)?;
    let mut last = None;
    for a in addrs {
        let r = match timeout {
            Some(t) => TcpStream::connect_timeout(&a, t),
            None => TcpStream::connect(a),
        };
        match r {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    Err(Error::Io(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no addresses"))))
}

/// The interfaces of this Linux host, read from `/sys/class/net/<name>/ifindex`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemInterfaces;

impl Interfaces for SystemInterfaces {
    fn if_nametoindex(&self, name: &[u8]) -> u32 {
        let Ok(name) = core::str::from_utf8(name) else { return 0 };
        if name.is_empty() || name.contains('/') || name == "." || name == ".." {
            return 0;
        }
        std::fs::read_to_string(std::format!("/sys/class/net/{name}/ifindex")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
    }
}
