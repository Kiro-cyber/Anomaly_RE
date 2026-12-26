//! Tier 3: In-Engine Fallback Relay (No Radmin Required).
//!
//! Provides transparent packet relaying for worst-case strict Symmetric NATs
//! or restrictive mobile hotspots without IPv6. Operates without installing
//! any virtual network adapters, drivers, or requiring administrator privileges.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

pub const RELAY_MAGIC: [u8; 4] = *b"XRRL"; // X-Ray Relay
pub const RELAY_HEADER_SIZE: usize = 16;
pub const MAX_RELAY_PAYLOAD: usize = 1400;
pub const MAX_RELAY_SESSIONS: usize = 1024;
pub const RELAY_SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug)]
struct RelaySession {
    slots: HashMap<u8, SocketAddr>,
    last_seen: Instant,
}

fn relay_session_available(sessions: &HashMap<u64, RelaySession>, session_id: u64) -> bool {
    sessions.contains_key(&session_id) || sessions.len() < MAX_RELAY_SESSIONS
}

fn valid_relay_datagram(data: &[u8], header: &RelayHeader) -> bool {
    header.payload_len as usize <= MAX_RELAY_PAYLOAD
        && data.len() == RELAY_HEADER_SIZE + header.payload_len as usize
        && header.source_slot != header.target_slot
}

/// Bind a session slot to its first observed endpoint. A later datagram from a
/// different endpoint must not be able to impersonate or take over that slot.
fn register_relay_slot(
    session_slots: &mut HashMap<u8, SocketAddr>,
    source_slot: u8,
    sender_addr: SocketAddr,
) -> bool {
    match session_slots.get(&source_slot) {
        Some(&registered_addr) => registered_addr == sender_addr,
        None => {
            session_slots.insert(source_slot, sender_addr);
            true
        }
    }
}

/// 16-byte fixed relay header encapsulating game datagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayHeader {
    pub magic: [u8; 4],
    pub session_id: u64,
    pub source_slot: u8,
    pub target_slot: u8,
    pub payload_len: u16,
}

impl RelayHeader {
    pub fn new(session_id: u64, source_slot: u8, target_slot: u8, payload_len: u16) -> Self {
        Self {
            magic: RELAY_MAGIC,
            session_id,
            source_slot,
            target_slot,
            payload_len,
        }
    }

    pub fn write_to(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.magic);
        out.extend_from_slice(&self.session_id.to_le_bytes());
        out.push(self.source_slot);
        out.push(self.target_slot);
        out.extend_from_slice(&self.payload_len.to_le_bytes());
    }

    pub fn read_from(data: &[u8]) -> Result<Self, &'static str> {
        if data.len() < RELAY_HEADER_SIZE {
            return Err("relay packet smaller than header");
        }
        let magic = [data[0], data[1], data[2], data[3]];
        if magic != RELAY_MAGIC {
            return Err("invalid relay magic");
        }
        let session_id = u64::from_le_bytes([
            data[4], data[5], data[6], data[7], data[8], data[9], data[10], data[11],
        ]);
        let source_slot = data[12];
        let target_slot = data[13];
        let payload_len = u16::from_le_bytes([data[14], data[15]]);

        Ok(Self {
            magic,
            session_id,
            source_slot,
            target_slot,
            payload_len,
        })
    }
}

/// Client component that routes packets through the fallback relay.
pub struct RelayClient {
    socket: UdpSocket,
    relay_addr: SocketAddr,
    session_id: u64,
    local_slot: u8,
    recv_buf: [u8; RELAY_HEADER_SIZE + MAX_RELAY_PAYLOAD + 1],
}

impl RelayClient {
    pub fn connect(relay_addr: SocketAddr, session_id: u64, local_slot: u8) -> io::Result<Self> {
        let bind_addr = if relay_addr.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let socket = UdpSocket::bind(bind_addr)?;
        socket.set_nonblocking(true)?;

        Ok(Self {
            socket,
            relay_addr,
            session_id,
            local_slot,
            recv_buf: [0u8; RELAY_HEADER_SIZE + MAX_RELAY_PAYLOAD + 1],
        })
    }

    /// Envelopes and transmits a game payload to the target slot via relay.
    pub fn send_relayed(&self, target_slot: u8, payload: &[u8]) -> io::Result<usize> {
        if payload.len() > MAX_RELAY_PAYLOAD || payload.len() > u16::MAX as usize {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "relay payload exceeds maximum size",
            ));
        }
        if target_slot == self.local_slot {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "relay target must differ from source",
            ));
        }
        let header = RelayHeader::new(
            self.session_id,
            self.local_slot,
            target_slot,
            payload.len() as u16,
        );
        let mut msg = Vec::with_capacity(RELAY_HEADER_SIZE + payload.len());
        header.write_to(&mut msg);
        msg.extend_from_slice(payload);
        self.socket.send_to(&msg, self.relay_addr)
    }

    /// Polls for incoming game payloads forwarded by the relay.
    ///
    /// Returns `Ok(Some((source_slot, payload)))` or `Ok(None)` if no packet available.
    pub fn poll_relayed(&mut self) -> io::Result<Option<(u8, &[u8])>> {
        match self.socket.recv_from(&mut self.recv_buf) {
            Ok((len, addr)) => {
                if addr != self.relay_addr || len < RELAY_HEADER_SIZE {
                    return Ok(None);
                }
                if let Ok(header) = RelayHeader::read_from(&self.recv_buf[..len]) {
                    if header.session_id != self.session_id
                        || header.target_slot != self.local_slot
                        || !valid_relay_datagram(&self.recv_buf[..len], &header)
                    {
                        return Ok(None);
                    }
                    let end = RELAY_HEADER_SIZE + header.payload_len as usize;
                    return Ok(Some((
                        header.source_slot,
                        &self.recv_buf[RELAY_HEADER_SIZE..end],
                    )));
                }
                Ok(None)
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}

/// Lightweight, in-engine packet relay server capable of routing co-op traffic.
pub struct RelayServer {
    socket: UdpSocket,
    // session_id -> endpoint bindings + inactivity timestamp
    sessions: HashMap<u64, RelaySession>,
    buf: [u8; RELAY_HEADER_SIZE + MAX_RELAY_PAYLOAD + 1],
}

impl RelayServer {
    pub fn bind(bind_addr: &str) -> io::Result<Self> {
        let socket = UdpSocket::bind(bind_addr)?;
        socket.set_nonblocking(true)?;

        Ok(Self {
            socket,
            sessions: HashMap::new(),
            buf: [0u8; RELAY_HEADER_SIZE + MAX_RELAY_PAYLOAD + 1],
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Processes incoming relay packets and forwards them to target peers.
    /// Returns the number of packets forwarded.
    pub fn forward_pending(&mut self) -> io::Result<usize> {
        let mut forwarded = 0;
        let now = Instant::now();
        self.sessions.retain(|_, session| {
            now.saturating_duration_since(session.last_seen) <= RELAY_SESSION_IDLE_TIMEOUT
        });

        loop {
            match self.socket.recv_from(&mut self.buf) {
                Ok((len, sender_addr)) => {
                    if len < RELAY_HEADER_SIZE {
                        continue;
                    }
                    if let Ok(header) = RelayHeader::read_from(&self.buf[..len]) {
                        if !valid_relay_datagram(&self.buf[..len], &header) {
                            continue;
                        }
                        // Bound memory use when unauthenticated peers send arbitrary session IDs.
                        if !relay_session_available(&self.sessions, header.session_id) {
                            continue;
                        }
                        // A session slot is bound to its first endpoint; reject
                        // attempts to replace that endpoint with a spoofed sender.
                        let session = self.sessions.entry(header.session_id).or_insert_with(|| {
                            RelaySession {
                                slots: HashMap::new(),
                                last_seen: now,
                            }
                        });
                        if !register_relay_slot(&mut session.slots, header.source_slot, sender_addr)
                        {
                            continue;
                        }
                        session.last_seen = now;

                        // If target slot is known, forward packet
                        if let Some(&target_addr) = session.slots.get(&header.target_slot) {
                            self.socket.send_to(&self.buf[..len], target_addr)?;
                            forwarded += 1;
                        }
                    }
                }
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }

        Ok(forwarded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_client_uses_an_ipv6_socket_for_an_ipv6_relay() {
        let relay_addr: SocketAddr = "[::1]:9".parse().unwrap();
        let client = RelayClient::connect(relay_addr, 7, 0).expect("bind IPv6 relay client");
        assert!(client.local_addr().unwrap().is_ipv6());
    }

    #[test]
    fn relay_session_slots_cannot_be_taken_over_by_another_endpoint() {
        let mut slots = HashMap::new();
        let original: SocketAddr = "127.0.0.1:10001".parse().unwrap();
        let attacker: SocketAddr = "127.0.0.1:10002".parse().unwrap();

        assert!(register_relay_slot(&mut slots, 0, original));
        assert!(!register_relay_slot(&mut slots, 0, attacker));
        assert!(register_relay_slot(&mut slots, 0, original));
        assert_eq!(slots.get(&0), Some(&original));
    }

    #[test]
    fn relay_session_capacity_is_bounded() {
        let mut sessions = HashMap::new();
        for session_id in 0..MAX_RELAY_SESSIONS as u64 {
            sessions.insert(
                session_id,
                RelaySession {
                    slots: HashMap::new(),
                    last_seen: Instant::now(),
                },
            );
        }
        assert_eq!(sessions.len(), MAX_RELAY_SESSIONS);
        assert!(relay_session_available(&sessions, 0));
        assert!(!relay_session_available(
            &sessions,
            MAX_RELAY_SESSIONS as u64
        ));
    }

    #[test]
    fn expired_relay_sessions_release_capacity() {
        let mut sessions = HashMap::new();
        sessions.insert(
            1,
            RelaySession {
                slots: HashMap::new(),
                last_seen: Instant::now() - RELAY_SESSION_IDLE_TIMEOUT - Duration::from_secs(1),
            },
        );
        let now = Instant::now();
        sessions.retain(|_, session| {
            now.saturating_duration_since(session.last_seen) <= RELAY_SESSION_IDLE_TIMEOUT
        });
        assert!(sessions.is_empty());
        assert!(relay_session_available(&sessions, 2));
    }

    #[test]
    fn relay_datagrams_reject_truncated_oversized_and_self_routed_payloads() {
        let header = RelayHeader::new(1, 0, 1, 4);
        let mut datagram = Vec::new();
        header.write_to(&mut datagram);
        datagram.extend_from_slice(b"data");
        assert!(valid_relay_datagram(&datagram, &header));
        assert!(!valid_relay_datagram(
            &datagram[..datagram.len() - 1],
            &header
        ));

        let oversized = RelayHeader::new(1, 0, 1, (MAX_RELAY_PAYLOAD + 1) as u16);
        let mut oversized_datagram = Vec::new();
        oversized.write_to(&mut oversized_datagram);
        oversized_datagram.resize(RELAY_HEADER_SIZE + oversized.payload_len as usize, 0);
        assert!(!valid_relay_datagram(&oversized_datagram, &oversized));

        let self_route = RelayHeader::new(1, 0, 0, 0);
        let mut self_route_datagram = Vec::new();
        self_route.write_to(&mut self_route_datagram);
        assert!(!valid_relay_datagram(&self_route_datagram, &self_route));
    }

    #[test]
    fn test_relay_header_roundtrip() {
        let header = RelayHeader::new(0x1122_3344_5566_7788, 1, 2, 42);
        let mut buf = Vec::new();
        header.write_to(&mut buf);
        assert_eq!(buf.len(), RELAY_HEADER_SIZE);

        let decoded = RelayHeader::read_from(&buf).expect("failed to decode relay header");
        assert_eq!(decoded, header);
    }

    #[test]
    fn test_in_engine_relay_loopback() {
        // Start relay server
        let mut relay = RelayServer::bind("127.0.0.1:0").expect("failed to bind relay");
        let relay_addr = relay.local_addr().unwrap();

        let session_id = 0x9999_8888_7777_6666;

        // Player 1 (Host, slot 0)
        let mut client1 =
            RelayClient::connect(relay_addr, session_id, 0).expect("failed to create client1");
        // Player 2 (Falcon, slot 1)
        let client2 =
            RelayClient::connect(relay_addr, session_id, 1).expect("failed to create client2");

        // Client 1 sends ping to register slot 0 with relay
        client1
            .send_relayed(1, b"reg0")
            .expect("failed send client1");
        relay.forward_pending().expect("forward failed");

        // Client 2 sends payload to slot 0
        client2
            .send_relayed(0, b"stalker_coop_payload")
            .expect("failed send client2");
        let forwarded = relay.forward_pending().expect("forward failed");
        assert!(forwarded >= 1, "relay should forward payload");

        // Client 1 polls for forwarded payload
        std::thread::sleep(std::time::Duration::from_millis(10));
        let polled = client1.poll_relayed().expect("poll failed");
        assert!(polled.is_some(), "client1 should receive forwarded payload");
        let (src_slot, data) = polled.unwrap();
        assert_eq!(src_slot, 1);
        assert_eq!(data, b"stalker_coop_payload");
    }
}
