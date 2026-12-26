//! Co-op session management and client/host state machines.

#![allow(clippy::collapsible_if)]

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use crate::protocol::{
    ConnectChallenge, ConnectRequest, ConnectResponse, EntityDelta, Heartbeat, LevelChangeNotice,
    PacketHeader, PacketType, flags,
};
use crate::reliability::ReliabilityTracker;
use crate::transport::{TransportConfig, UdpTransport};

fn ack_flags(base: u8, tracker: &ReliabilityTracker) -> u8 {
    if tracker.has_received_packets() {
        base | flags::ACK_VALID
    } else {
        base
    }
}

pub const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(500);
pub const TIMEOUT_THRESHOLD: Duration = Duration::from_secs(5);

fn heartbeat_due(last_sent: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_sent) >= HEARTBEAT_INTERVAL
}

fn session_timed_out(last_seen: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_seen) > TIMEOUT_THRESHOLD
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRole {
    Host,
    Client,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientState {
    Disconnected,
    SendingRequest,
    Challenged,
    Connected,
    DisconnectedTimeout,
}

pub struct PeerInfo {
    pub slot: u8,
    pub lan_id: u64,
    pub nickname: String,
    pub endpoint: SocketAddr,
    pub last_seen: Instant,
    pub reliability: ReliabilityTracker,
}

/// Manages a co-op host session accepting connections from peer players.
pub struct HostSession {
    transport: UdpTransport,
    session_id: u64,
    tick_rate: u8,
    peer: Option<PeerInfo>,
    expected_cookie: u64,
    incoming_level_notices: Vec<LevelChangeNotice>,
}

impl HostSession {
    pub fn new(port: u16, use_ipv6: bool) -> std::io::Result<Self> {
        let transport = UdpTransport::bind(TransportConfig {
            port,
            use_ipv6,
            non_blocking: true,
        })?;

        Ok(Self {
            transport,
            session_id: 0x54414c4b45520001, // 'TALKER\0\1'
            tick_rate: 60,
            peer: None,
            expected_cookie: 0xfeed_cafe_1234_5678,
            incoming_level_notices: Vec::new(),
        })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.transport.local_addr()
    }

    pub fn has_peer(&self) -> bool {
        self.peer.is_some()
    }

    pub fn peer_nickname(&self) -> Option<&str> {
        self.peer.as_ref().map(|p| p.nickname.as_str())
    }

    pub fn peer_lan_id(&self) -> Option<u64> {
        self.peer.as_ref().map(|p| p.lan_id)
    }

    /// Ticks the host session, processing incoming packets and connection handshakes.
    pub fn update(&mut self) -> std::io::Result<Vec<EntityDelta>> {
        let mut deltas = Vec::new();

        while let Some((header, payload, addr)) = self.transport.poll_packet()? {
            match header.packet_type {
                PacketType::ConnectRequest => {
                    // A host session supports one peer. Do not let a new endpoint
                    // replace an already connected peer by sending another request.
                    if self.peer.as_ref().is_some_and(|peer| peer.endpoint != addr) {
                        continue;
                    }
                    if let Ok(req) = ConnectRequest::read_from(payload) {
                        if req.protocol_version != crate::protocol::PROTOCOL_VERSION {
                            continue;
                        }
                        // Generate challenge response
                        let challenge = ConnectChallenge {
                            cookie: self.expected_cookie,
                        };
                        let challenge_hdr = PacketHeader::new(
                            PacketType::ConnectChallenge,
                            flags::ACK_VALID,
                            0,
                            header.sequence,
                            0,
                        );
                        let mut msg = Vec::new();
                        challenge_hdr.write_to(&mut msg);
                        challenge.write_to(&mut msg);
                        self.transport.send_to(&msg, addr)?;

                        // Retransmitted connection requests are expected when a
                        // challenge/response is lost. Preserve the existing reliability
                        // window for the same endpoint instead of resetting live session state.
                        if let Some(peer) = self.peer.as_mut() {
                            if peer.endpoint == addr {
                                let _ = peer.reliability.record_received_packet(header.sequence);
                                peer.last_seen = Instant::now();
                            }
                        } else {
                            let mut rel = ReliabilityTracker::new();
                            rel.on_packet_received(header.sequence);
                            self.peer = Some(PeerInfo {
                                slot: 1,
                                lan_id: req.lan_id,
                                nickname: req.nickname,
                                endpoint: addr,
                                last_seen: Instant::now(),
                                reliability: rel,
                            });
                        }
                    }
                }
                PacketType::ConnectChallenge => {
                    // Client answering challenge
                    if let Ok(challenge) = ConnectChallenge::read_from(payload) {
                        if challenge.cookie == self.expected_cookie {
                            if let Some(peer) = &mut self.peer {
                                // The challenge response must come from the endpoint
                                // that issued the accepted connection request.
                                if peer.endpoint != addr {
                                    continue;
                                }
                                peer.last_seen = Instant::now();

                                let (ack, ack_bits) = peer.reliability.generate_ack();
                                let resp = ConnectResponse {
                                    accepted: true,
                                    assigned_slot: 1,
                                    session_id: self.session_id,
                                    tick_rate: self.tick_rate,
                                };
                                let resp_hdr = PacketHeader::new(
                                    PacketType::ConnectResponse,
                                    ack_flags(
                                        flags::RELIABLE | flags::ACK_REQUIRED,
                                        &peer.reliability,
                                    ),
                                    peer.reliability.next_sequence(),
                                    ack,
                                    ack_bits,
                                );
                                let mut msg = Vec::new();
                                resp_hdr.write_to(&mut msg);
                                resp.write_to(&mut msg);
                                self.transport.send_to(&msg, addr)?;
                            }
                        }
                    }
                }
                PacketType::Heartbeat => {
                    let Ok(client_heartbeat) = Heartbeat::read_from(payload) else {
                        continue;
                    };
                    if let Some(peer) = &mut self.peer {
                        if peer.endpoint == addr {
                            if !peer.reliability.record_received_packet(header.sequence) {
                                continue;
                            }
                            peer.last_seen = Instant::now();
                            if header.flags & flags::ACK_VALID != 0 {
                                peer.reliability
                                    .process_incoming_ack(header.ack, header.ack_bits);
                            }

                            // Reply with pong heartbeat
                            let (ack, ack_bits) = peer.reliability.generate_ack();
                            let hb = Heartbeat {
                                client_time_ms: client_heartbeat.client_time_ms,
                                server_time_ms: 0,
                            };
                            let hb_hdr = PacketHeader::new(
                                PacketType::Heartbeat,
                                ack_flags(0, &peer.reliability),
                                peer.reliability.next_sequence(),
                                ack,
                                ack_bits,
                            );
                            let mut msg = Vec::new();
                            hb_hdr.write_to(&mut msg);
                            hb.write_to(&mut msg);
                            self.transport.send_to(&msg, addr)?;
                        }
                    }
                }
                PacketType::EntityDelta => {
                    if let Some(peer) = &mut self.peer {
                        if peer.endpoint == addr {
                            if !peer.reliability.record_received_packet(header.sequence) {
                                continue;
                            }
                            peer.last_seen = Instant::now();
                            if header.flags & flags::ACK_VALID != 0 {
                                peer.reliability
                                    .process_incoming_ack(header.ack, header.ack_bits);
                            }

                            if let Ok(delta) = EntityDelta::read_from(payload) {
                                deltas.push(delta);
                            }
                        }
                    }
                }
                PacketType::LevelChangeNotice => {
                    if let Some(peer) = &mut self.peer {
                        if peer.endpoint == addr {
                            if !peer.reliability.record_received_packet(header.sequence) {
                                continue;
                            }
                            peer.last_seen = Instant::now();
                            if header.flags & flags::ACK_VALID != 0 {
                                peer.reliability
                                    .process_incoming_ack(header.ack, header.ack_bits);
                            }

                            if let Ok(notice) = LevelChangeNotice::read_from(payload) {
                                self.incoming_level_notices.push(notice);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if self
            .peer
            .as_ref()
            .is_some_and(|peer| session_timed_out(peer.last_seen, Instant::now()))
        {
            self.peer = None;
            self.incoming_level_notices.clear();
        } else {
            let mut resend_failed = false;
            if let Some(peer) = &mut self.peer {
                for packet in peer.reliability.collect_resends() {
                    self.transport.send_to(&packet.payload, peer.endpoint)?;
                }
                resend_failed = peer.reliability.is_exhausted();
            }
            if resend_failed {
                self.peer = None;
                self.incoming_level_notices.clear();
            }
        }

        Ok(deltas)
    }

    /// Drain queued incoming [`LevelChangeNotice`] packets from the connected peer.
    pub fn drain_level_change_notices(&mut self) -> Vec<LevelChangeNotice> {
        std::mem::take(&mut self.incoming_level_notices)
    }

    /// Sends a synchronous co-op [`LevelChangeNotice`] packet to the connected peer.
    pub fn send_level_change_notice(&mut self, notice: &LevelChangeNotice) -> std::io::Result<()> {
        if let Some(peer) = &mut self.peer {
            if !peer.reliability.can_queue_reliable() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    "reliable packet queue is full",
                ));
            }
            let (ack, ack_bits) = peer.reliability.generate_ack();
            let seq = peer.reliability.next_sequence();
            let header = PacketHeader::new(
                PacketType::LevelChangeNotice,
                ack_flags(flags::RELIABLE | flags::ACK_REQUIRED, &peer.reliability),
                seq,
                ack,
                ack_bits,
            );
            let mut msg = Vec::new();
            header.write_to(&mut msg);
            notice.write_to(&mut msg);
            self.transport.send_to(&msg, peer.endpoint)?;
            peer.reliability.queue_reliable(seq, msg);
        }
        Ok(())
    }

    /// Sends an entity delta update to the connected peer.
    pub fn send_entity_delta(&mut self, delta: &EntityDelta) -> std::io::Result<()> {
        if let Some(peer) = &mut self.peer {
            let (ack, ack_bits) = peer.reliability.generate_ack();
            let seq = peer.reliability.next_sequence();
            let header = PacketHeader::new(
                PacketType::EntityDelta,
                ack_flags(0, &peer.reliability),
                seq,
                ack,
                ack_bits,
            );
            let mut msg = Vec::new();
            header.write_to(&mut msg);
            delta.write_to(&mut msg);
            self.transport.send_to(&msg, peer.endpoint)?;
        }
        Ok(())
    }
}

/// Manages a co-op client session connected to a host.
pub struct ClientSession {
    transport: UdpTransport,
    host_addr: SocketAddr,
    lan_id: u64,
    nickname: String,
    state: ClientState,
    assigned_slot: Option<u8>,
    session_id: Option<u64>,
    reliability: ReliabilityTracker,
    last_sent_request: Instant,
    last_sent_heartbeat: Instant,
    last_heard: Instant,
    incoming_level_notices: Vec<LevelChangeNotice>,
}

impl ClientSession {
    pub fn connect(
        host_addr: SocketAddr,
        lan_id: u64,
        nickname: &str,
        use_ipv6: bool,
    ) -> std::io::Result<Self> {
        let transport = UdpTransport::bind(TransportConfig {
            port: 0,
            use_ipv6,
            non_blocking: true,
        })?;

        let mut session = Self {
            transport,
            host_addr,
            lan_id,
            nickname: nickname.to_string(),
            state: ClientState::SendingRequest,
            assigned_slot: None,
            session_id: None,
            reliability: ReliabilityTracker::new(),
            last_sent_request: Instant::now() - Duration::from_secs(1),
            last_sent_heartbeat: Instant::now() - HEARTBEAT_INTERVAL,
            last_heard: Instant::now(),
            incoming_level_notices: Vec::new(),
        };

        session.send_connect_request()?;
        Ok(session)
    }

    pub fn state(&self) -> ClientState {
        self.state
    }

    pub fn assigned_slot(&self) -> Option<u8> {
        self.assigned_slot
    }

    fn send_connect_request(&mut self) -> std::io::Result<()> {
        let req = ConnectRequest {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            lan_id: self.lan_id,
            nickname: self.nickname.clone(),
        };
        let (ack, ack_bits) = self.reliability.generate_ack();
        let hdr = PacketHeader::new(
            PacketType::ConnectRequest,
            ack_flags(flags::RELIABLE, &self.reliability),
            self.reliability.next_sequence(),
            ack,
            ack_bits,
        );
        let mut msg = Vec::new();
        hdr.write_to(&mut msg);
        req.write_to(&mut msg);

        self.last_sent_request = Instant::now();
        self.transport.send_to(&msg, self.host_addr)?;
        Ok(())
    }

    /// Ticks the client session, advancing connection state and processing packets.
    pub fn update(&mut self) -> std::io::Result<Vec<EntityDelta>> {
        let mut deltas = Vec::new();

        // Resend connection request while pending, otherwise maintain the connected session.
        if matches!(
            self.state,
            ClientState::SendingRequest | ClientState::Challenged
        ) && self.last_sent_request.elapsed() > Duration::from_millis(250)
        {
            self.send_connect_request()?;
        }
        while let Some((header, payload, addr)) = self.transport.poll_packet()? {
            if addr != self.host_addr {
                continue;
            }

            // Challenge packets are deliberately repeatable so a lost handshake
            // response can be recovered. Gameplay/control packets are processed once.
            if header.packet_type != PacketType::ConnectChallenge
                && !self.reliability.record_received_packet(header.sequence)
            {
                continue;
            }
            if header.flags & flags::ACK_VALID != 0 {
                self.reliability
                    .process_incoming_ack(header.ack, header.ack_bits);
            }
            // Challenges are repeatable handshake control packets that reuse a fixed
            // sequence number; recording them would make the first real host packet
            // (the ConnectResponse at sequence 0) look like a duplicate.
            self.last_heard = Instant::now();

            match header.packet_type {
                PacketType::ConnectChallenge => {
                    if self.state != ClientState::Connected
                        && let Ok(challenge) = ConnectChallenge::read_from(payload)
                    {
                        self.state = ClientState::Challenged;

                        // Answer challenge back to host
                        let (ack, ack_bits) = self.reliability.generate_ack();
                        let hdr = PacketHeader::new(
                            PacketType::ConnectChallenge,
                            ack_flags(0, &self.reliability),
                            self.reliability.next_sequence(),
                            ack,
                            ack_bits,
                        );
                        let mut msg = Vec::new();
                        hdr.write_to(&mut msg);
                        challenge.write_to(&mut msg);
                        self.transport.send_to(&msg, self.host_addr)?;
                    }
                }
                PacketType::ConnectResponse => {
                    if let Ok(resp) = ConnectResponse::read_from(payload) {
                        if resp.accepted && resp.session_id != 0 && resp.tick_rate != 0 {
                            self.state = ClientState::Connected;
                            self.assigned_slot = Some(resp.assigned_slot);
                            self.session_id = Some(resp.session_id);
                        }
                    }
                }
                PacketType::EntityDelta => {
                    if let Ok(delta) = EntityDelta::read_from(payload) {
                        deltas.push(delta);
                    }
                }
                PacketType::LevelChangeNotice => {
                    if let Ok(notice) = LevelChangeNotice::read_from(payload) {
                        self.incoming_level_notices.push(notice);
                    }
                }
                _ => {}
            }
        }

        self.update_timeout(Instant::now());
        if self.state == ClientState::Connected {
            for packet in self.reliability.collect_resends() {
                self.transport.send_to(&packet.payload, self.host_addr)?;
            }
            if self.reliability.is_exhausted() {
                self.state = ClientState::DisconnectedTimeout;
                self.assigned_slot = None;
                self.session_id = None;
                self.incoming_level_notices.clear();
            }
        }
        if self.state == ClientState::Connected
            && heartbeat_due(self.last_sent_heartbeat, Instant::now())
        {
            self.send_heartbeat()?;
        }
        Ok(deltas)
    }

    fn update_timeout(&mut self, now: Instant) {
        if self.state == ClientState::Connected && session_timed_out(self.last_heard, now) {
            self.state = ClientState::DisconnectedTimeout;
            self.assigned_slot = None;
            self.session_id = None;
            self.incoming_level_notices.clear();
            self.reliability.clear_pending_reliable();
        }
    }

    fn send_heartbeat(&mut self) -> std::io::Result<()> {
        let (ack, ack_bits) = self.reliability.generate_ack();
        let header = PacketHeader::new(
            PacketType::Heartbeat,
            ack_flags(0, &self.reliability),
            self.reliability.next_sequence(),
            ack,
            ack_bits,
        );
        let mut msg = Vec::new();
        header.write_to(&mut msg);
        Heartbeat {
            client_time_ms: 0,
            server_time_ms: 0,
        }
        .write_to(&mut msg);
        self.transport.send_to(&msg, self.host_addr)?;
        self.last_sent_heartbeat = Instant::now();
        Ok(())
    }

    /// Drain queued incoming [`LevelChangeNotice`] packets from the host.
    pub fn drain_level_change_notices(&mut self) -> Vec<LevelChangeNotice> {
        std::mem::take(&mut self.incoming_level_notices)
    }

    /// Sends a synchronous co-op [`LevelChangeNotice`] packet to the host.
    pub fn send_level_change_notice(&mut self, notice: &LevelChangeNotice) -> std::io::Result<()> {
        if self.state != ClientState::Connected {
            return Ok(());
        }
        if !self.reliability.can_queue_reliable() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "reliable packet queue is full",
            ));
        }
        let (ack, ack_bits) = self.reliability.generate_ack();
        let seq = self.reliability.next_sequence();
        let header = PacketHeader::new(
            PacketType::LevelChangeNotice,
            ack_flags(flags::RELIABLE | flags::ACK_REQUIRED, &self.reliability),
            seq,
            ack,
            ack_bits,
        );
        let mut msg = Vec::new();
        header.write_to(&mut msg);
        notice.write_to(&mut msg);
        self.transport.send_to(&msg, self.host_addr)?;
        self.reliability.queue_reliable(seq, msg);
        Ok(())
    }

    /// Sends client player entity delta to host.
    pub fn send_entity_delta(&mut self, delta: &EntityDelta) -> std::io::Result<()> {
        if self.state != ClientState::Connected {
            return Ok(());
        }

        let (ack, ack_bits) = self.reliability.generate_ack();
        let seq = self.reliability.next_sequence();
        let header = PacketHeader::new(
            PacketType::EntityDelta,
            ack_flags(0, &self.reliability),
            seq,
            ack,
            ack_bits,
        );
        let mut msg = Vec::new();
        header.write_to(&mut msg);
        delta.write_to(&mut msg);
        self.transport.send_to(&msg, self.host_addr)?;
        Ok(())
    }
}

#[cfg(test)]
mod ack_flag_tests {
    use super::*;

    #[test]
    fn sequence_zero_is_acknowledged_only_when_an_ack_is_present() {
        let mut tracker = ReliabilityTracker::new();
        assert_eq!(ack_flags(0, &tracker), 0);
        tracker.on_packet_received(0);
        assert_eq!(ack_flags(0, &tracker), flags::ACK_VALID);
    }
}

#[cfg(test)]
mod session_timing_tests {
    use super::*;

    #[test]
    fn heartbeat_and_timeout_thresholds_are_enforced() {
        let now = Instant::now();
        assert!(heartbeat_due(now - HEARTBEAT_INTERVAL, now));
        assert!(!heartbeat_due(now - HEARTBEAT_INTERVAL / 2, now));
        assert!(session_timed_out(
            now - TIMEOUT_THRESHOLD - Duration::from_millis(1),
            now
        ));
        assert!(!session_timed_out(now - TIMEOUT_THRESHOLD, now));
    }

    #[test]
    fn client_and_host_complete_coop_handshake() {
        let mut host = HostSession::new(0, false).unwrap();
        let host_addr = host.local_addr().unwrap();
        let host_addr = SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            host_addr.port(),
        );
        let mut client = ClientSession::connect(host_addr, 7, "handshake-test", false).unwrap();

        for _ in 0..100 {
            host.update().unwrap();
            client.update().unwrap();
            if client.state() == ClientState::Connected {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        assert_eq!(client.state(), ClientState::Connected);
        assert!(host.has_peer());

        client.last_sent_heartbeat = Instant::now() - HEARTBEAT_INTERVAL;
        client.update().unwrap();
        host.update().unwrap();
        assert!(
            host.peer
                .as_ref()
                .is_some_and(|peer| peer.last_seen.elapsed() < Duration::from_secs(1))
        );

        let notice = LevelChangeNotice {
            transition_id: 2,
            sender_slot: 0,
            phase: crate::protocol::LevelChangePhase::PrepareTransition,
            source_level: "l01_escape".to_string(),
            target_level: "l02_garbage".to_string(),
            target_point: "start".to_string(),
            spawn_pos: [1.0, 2.0, 3.0],
            spawn_angles: [0.0; 3],
            game_vertex_id: 4,
            level_vertex_id: 5,
        };
        client.send_level_change_notice(&notice).unwrap();
        assert_eq!(client.reliability.pending_reliable_count(), 1);
        host.update().unwrap();
        assert_eq!(host.drain_level_change_notices(), vec![notice]);

        client.last_sent_heartbeat = Instant::now() - HEARTBEAT_INTERVAL;
        client.update().unwrap();
        host.update().unwrap();
        client.update().unwrap();
        assert_eq!(client.reliability.pending_reliable_count(), 0);
    }

    #[test]
    fn host_rejects_peer_replacement_and_off_endpoint_challenge() {
        use std::net::UdpSocket;

        let mut host = HostSession::new(0, false).expect("bind host");
        let bound_addr = host.local_addr().expect("host address");
        // The host binds to the wildcard address; clients must target loopback.
        let target = SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            bound_addr.port(),
        );
        let first = UdpSocket::bind("127.0.0.1:0").expect("bind first peer");
        let second = UdpSocket::bind("127.0.0.1:0").expect("bind second peer");

        let mut request = Vec::new();
        PacketHeader::new(PacketType::ConnectRequest, 0, 1, 0, 0).write_to(&mut request);
        ConnectRequest {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            lan_id: 11,
            nickname: "first".to_string(),
        }
        .write_to(&mut request);
        first.send_to(&request, target).expect("first request");
        host.update().expect("accept first peer");
        let first_endpoint = first.local_addr().unwrap();
        assert_eq!(host.peer.as_ref().unwrap().endpoint, first_endpoint);

        let mut replacement = Vec::new();
        PacketHeader::new(PacketType::ConnectRequest, 0, 2, 0, 0).write_to(&mut replacement);
        ConnectRequest {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            lan_id: 22,
            nickname: "second".to_string(),
        }
        .write_to(&mut replacement);
        second
            .send_to(&replacement, target)
            .expect("replacement request");

        let mut forged_challenge = Vec::new();
        PacketHeader::new(PacketType::ConnectChallenge, 0, 3, 0, 0).write_to(&mut forged_challenge);
        ConnectChallenge {
            cookie: host.expected_cookie,
        }
        .write_to(&mut forged_challenge);
        second
            .send_to(&forged_challenge, target)
            .expect("off-endpoint challenge");

        host.update().expect("reject peer takeover");
        let peer = host.peer.as_ref().expect("original peer remains");
        assert_eq!(peer.endpoint, first_endpoint);
        assert_eq!(peer.lan_id, 11);
        assert_eq!(peer.nickname, "first");
    }

    #[test]
    fn repeated_connect_request_preserves_existing_reliability_state() {
        use std::net::UdpSocket;

        let mut host = HostSession::new(0, false).expect("bind host");
        let bound = host.local_addr().expect("host address");
        let target = SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            bound.port(),
        );
        let client = UdpSocket::bind("127.0.0.1:0").expect("bind client");

        let send_request = |sequence: u32| {
            let mut packet = Vec::new();
            PacketHeader::new(PacketType::ConnectRequest, 0, sequence, 0, 0).write_to(&mut packet);
            ConnectRequest {
                protocol_version: crate::protocol::PROTOCOL_VERSION,
                lan_id: 7,
                nickname: "retrying-client".into(),
            }
            .write_to(&mut packet);
            client
                .send_to(&packet, target)
                .expect("send connect request");
        };

        send_request(1);
        host.update().expect("accept initial request");
        let peer = host.peer.as_mut().expect("peer accepted");
        peer.reliability.queue_reliable(77, vec![1, 2, 3]);
        assert_eq!(peer.reliability.pending_reliable_count(), 1);

        send_request(2);
        host.update().expect("process retransmitted request");
        let peer = host.peer.as_ref().expect("peer remains connected");
        assert_eq!(peer.nickname, "retrying-client");
        assert_eq!(peer.reliability.pending_reliable_count(), 1);
        assert_eq!(peer.reliability.generate_ack().0, 2);
    }

    #[test]
    fn host_drops_peer_after_heartbeat_timeout() {
        let now = Instant::now();
        let mut host = HostSession::new(0, false).unwrap();
        host.peer = Some(PeerInfo {
            slot: 1,
            lan_id: 7,
            nickname: "stale".to_string(),
            endpoint: SocketAddr::from(([127, 0, 0, 1], 5445)),
            last_seen: now - TIMEOUT_THRESHOLD - Duration::from_millis(1),
            reliability: ReliabilityTracker::new(),
        });

        host.update().unwrap();
        assert!(!host.has_peer());
    }

    #[test]
    fn timed_out_client_clears_connected_state() {
        let now = Instant::now();
        let transport = UdpTransport::bind(TransportConfig {
            port: 0,
            use_ipv6: false,
            non_blocking: true,
        })
        .unwrap();
        let mut client = ClientSession {
            transport,
            host_addr: SocketAddr::from(([127, 0, 0, 1], 5445)),
            lan_id: 1,
            nickname: "timeout-test".to_string(),
            state: ClientState::Connected,
            assigned_slot: Some(1),
            session_id: Some(7),
            reliability: ReliabilityTracker::new(),
            last_sent_request: now,
            last_sent_heartbeat: now,
            last_heard: now - TIMEOUT_THRESHOLD - Duration::from_millis(1),
            incoming_level_notices: Vec::new(),
        };

        client.update_timeout(now);
        assert_eq!(client.state(), ClientState::DisconnectedTimeout);
        assert_eq!(client.assigned_slot(), None);
        assert_eq!(client.session_id, None);
    }
}

#[cfg(test)]
mod malformed_packet_tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, UdpSocket};
    use std::thread;

    #[test]
    fn host_drops_truncated_heartbeat_without_panicking() {
        let mut host = HostSession::new(0, false).expect("bind host");
        let host_addr = host.local_addr().expect("host address");
        let target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), host_addr.port());
        let client = UdpSocket::bind("127.0.0.1:0").expect("bind client");

        let mut incompatible = Vec::new();
        PacketHeader::new(PacketType::ConnectRequest, 0, 1, 0, 0).write_to(&mut incompatible);
        ConnectRequest {
            protocol_version: crate::protocol::PROTOCOL_VERSION + 1,
            lan_id: 7,
            nickname: "wrong-version".to_string(),
        }
        .write_to(&mut incompatible);
        client
            .send_to(&incompatible, target)
            .expect("send incompatible request");
        for _ in 0..10 {
            host.update().expect("reject incompatible request");
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!host.has_peer());

        let mut connect = Vec::new();
        PacketHeader::new(PacketType::ConnectRequest, 0, 2, 0, 0).write_to(&mut connect);
        ConnectRequest {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            lan_id: 7,
            nickname: "test".to_string(),
        }
        .write_to(&mut connect);
        client
            .send_to(&connect, target)
            .expect("send connect request");
        for _ in 0..20 {
            host.update().expect("process connect request");
            if host.has_peer() {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert!(host.has_peer());

        let mut malformed = Vec::new();
        PacketHeader::new(PacketType::Heartbeat, 0, 3, 0, 0).write_to(&mut malformed);
        client
            .send_to(&malformed, target)
            .expect("send truncated heartbeat");

        for _ in 0..20 {
            host.update().expect("malformed heartbeat must be ignored");
            thread::sleep(Duration::from_millis(1));
        }
    }
}
