//! Where subsegment documents go.

use std::fmt;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

/// Destination of finished subsegments.
pub trait Emitter: Send + Sync + 'static {
    /// Sends one subsegment document. Errors are swallowed: tracing must never break the
    /// function.
    fn emit(&self, document: &Value);
}

/// Sends documents to the X-Ray daemon over UDP, the way the X-Ray SDKs do. In Lambda the
/// daemon address comes from `AWS_XRAY_DAEMON_ADDRESS`.
pub struct UdpEmitter {
    socket: Option<UdpSocket>,
    address: SocketAddr,
}

impl fmt::Debug for UdpEmitter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UdpEmitter")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// Header line the X-Ray daemon expects before each document.
pub const DAEMON_HEADER: &str = "{\"format\": \"json\", \"version\": 1}\n";

impl UdpEmitter {
    /// Creates an emitter for `address` (`host:port`).
    ///
    /// # Errors
    ///
    /// When the address cannot be resolved.
    pub fn new(address: &str) -> std::io::Result<Self> {
        let address = address
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| std::io::Error::other("daemon address resolved to nothing"))?;
        let bind = if address.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        Ok(Self {
            socket: UdpSocket::bind(bind).ok(),
            address,
        })
    }

    /// Reads the UDP address from an `AWS_XRAY_DAEMON_ADDRESS` value, which is either
    /// `host:port` or `tcp:host:port udp:host:port`.
    ///
    /// ```
    /// use powertools_tracer::UdpEmitter;
    ///
    /// assert_eq!(UdpEmitter::udp_address("169.254.79.129:2000"), Some("169.254.79.129:2000"));
    /// assert_eq!(UdpEmitter::udp_address("tcp:127.0.0.1:2000 udp:127.0.0.2:2001"), Some("127.0.0.2:2001"));
    /// ```
    #[must_use]
    pub fn udp_address(value: &str) -> Option<&str> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        if value.contains(' ') || value.starts_with("udp:") || value.starts_with("tcp:") {
            return value
                .split_whitespace()
                .find_map(|part| part.strip_prefix("udp:"));
        }
        Some(value)
    }
}

impl Emitter for UdpEmitter {
    fn emit(&self, document: &Value) {
        let Some(socket) = &self.socket else { return };
        let Ok(body) = serde_json::to_string(document) else {
            return;
        };
        let packet = format!("{DAEMON_HEADER}{body}");
        // UDP send errors are ignored on purpose: a lost trace must not fail an invocation.
        let _ = socket.send_to(packet.as_bytes(), self.address);
    }
}

/// Keeps documents in memory. Use it in tests to check what would be sent to X-Ray.
#[derive(Debug, Clone, Default)]
pub struct MemoryEmitter {
    documents: Arc<Mutex<Vec<Value>>>,
}

impl MemoryEmitter {
    /// Creates an empty emitter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every document emitted so far, oldest first.
    #[must_use]
    pub fn documents(&self) -> Vec<Value> {
        self.documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Emitter for MemoryEmitter {
    fn emit(&self, document: &Value) {
        self.documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(document.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn udp_packets_carry_the_daemon_header_and_the_document() {
        let daemon = UdpSocket::bind("127.0.0.1:0").unwrap();
        daemon
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let emitter = UdpEmitter::new(&daemon.local_addr().unwrap().to_string()).unwrap();
        emitter.emit(&serde_json::json!({"name": "## handler"}));
        let mut buf = [0_u8; 1024];
        let len = daemon.recv(&mut buf).unwrap();
        let packet = std::str::from_utf8(&buf[..len]).unwrap();
        assert_eq!(
            packet,
            format!("{DAEMON_HEADER}{{\"name\":\"## handler\"}}")
        );
    }

    #[test]
    fn daemon_address_forms() {
        assert_eq!(UdpEmitter::udp_address(""), None);
        assert_eq!(UdpEmitter::udp_address("tcp:127.0.0.1:2000"), None);
        assert_eq!(
            UdpEmitter::udp_address("udp:127.0.0.1:2000"),
            Some("127.0.0.1:2000")
        );
    }
}
