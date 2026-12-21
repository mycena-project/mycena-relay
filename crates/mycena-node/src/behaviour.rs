// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Mycena Project
//
// rustc 1.100 flags `unreachable_code` inside the libp2p 0.47 `NetworkBehaviour`
// derive. Every generated token uses the derive's call-site span, so the lint
// points at `#[derive(NetworkBehaviour)]` and cannot be allowed on that line
// alone. The generated poll and connection-handler code is what the swarm runs.
// The allow stays in this module so the rest of the crate is still checked.
#![allow(unreachable_code)]
use libp2p::kad::store::MemoryStore;
use libp2p::{
    gossipsub::{self, MessageAuthenticity},
    identify, kad, mdns, ping, relay,
    request_response::{self, ProtocolSupport},
    swarm::NetworkBehaviour,
    StreamProtocol,
};
use mycena_core::data::now_ms;
use mycena_core::mesh_profile::MeshProfile;
use mycena_core::transport::WireMessage;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectMessageRequest {
    pub message: WireMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectMessageResponse {
    pub message_id: String,
    pub accepted: bool,
    pub received_at_ms: u64,
}

#[derive(NetworkBehaviour)]
pub struct MeshBehaviour {
    pub relay: relay::client::Behaviour,
    pub dcutr: libp2p::dcutr::Behaviour,
    /// Holds a stream open to the public relay. That relay closes a connection
    /// after 10s with no stream, which drops the circuit reservation.
    pub ping: ping::Behaviour,
    pub identify: identify::Behaviour,
    pub mdns: mdns::tokio::Behaviour,
    pub gossip: gossipsub::Behaviour,
    pub direct: request_response::cbor::Behaviour<DirectMessageRequest, DirectMessageResponse>,
    /// Kademlia records are in-memory for beta: rendezvous HTTP + mDNS refill
    /// the table after restart. Persisting the DHT is a follow-up; do not treat
    /// kad as durable bootstrap.
    pub kad: kad::Behaviour<MemoryStore>,
}

#[allow(clippy::expect_used)] // INVARIANT: MeshProfile params + signed local key initialize libp2p behaviours.
impl MeshBehaviour {
    pub fn new(
        local_key: &libp2p::identity::Keypair,
        relay: relay::client::Behaviour,
        mesh_profile: MeshProfile,
    ) -> Self {
        let local_peer_id = local_key.public().to_peer_id();
        let params = mesh_profile.params();
        let gossip_config = gossipsub::ConfigBuilder::default()
            .mesh_n(params.mesh_n)
            .mesh_n_low(params.mesh_n_low)
            .mesh_n_high(params.mesh_n_high)
            .mesh_outbound_min(params.mesh_outbound_min)
            .heartbeat_interval(Duration::from_secs(params.heartbeat_interval_secs))
            .history_length(params.history_length)
            .history_gossip(params.history_gossip)
            .build()
            // INVARIANT: MeshProfile params always satisfy gossipsub ConfigBuilder constraints.
            .expect("gossipsub config");
        let gossip = gossipsub::Behaviour::new(
            MessageAuthenticity::Signed(local_key.clone()),
            gossip_config,
        )
        // INVARIANT: signed local key + valid config always initialize gossipsub.
        .expect("gossipsub init");

        let mdns = mdns::tokio::Behaviour::new(mdns::Config::default(), local_peer_id)
            // INVARIANT: default mdns config + valid peer id always initialize.
            .expect("mdns init");
        let direct = request_response::cbor::Behaviour::new(
            [(
                StreamProtocol::new(mycena_core::protocol::DIRECT_REQUEST_PROTOCOL),
                ProtocolSupport::Full,
            )],
            request_response::Config::default(),
        );
        let identify = identify::Behaviour::new(identify::Config::new(
            mycena_core::protocol::IDENTIFY_PROTOCOL.into(),
            local_key.public(),
        ));

        let mut kad_config =
            kad::Config::new(StreamProtocol::new(mycena_core::protocol::KAD_PROTOCOL));
        kad_config.set_query_timeout(Duration::from_secs(60));
        let kad =
            kad::Behaviour::with_config(local_peer_id, MemoryStore::new(local_peer_id), kad_config);

        Self {
            relay,
            dcutr: libp2p::dcutr::Behaviour::new(local_peer_id),
            ping: ping::Behaviour::new(ping::Config::new().with_interval(PING_INTERVAL)),
            identify,
            mdns,
            gossip,
            direct,
            kad,
        }
    }
}

pub fn make_direct_response(message_id: String) -> DirectMessageResponse {
    DirectMessageResponse {
        message_id,
        accepted: true,
        received_at_ms: now_ms(),
    }
}

/// Keep-alive ping interval. Must stay below the public relay's 120 s idle
/// timeout; the libp2p default (15 s) woke the phone radio four times a minute.
pub const PING_INTERVAL: Duration = Duration::from_secs(60);
