// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Mycena Project
//! HTTP status + signed rendezvous surface for the bootstrap relay.

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use mycena_l0_facade::lock_recover::{read_rwlock_or_recover, write_rwlock_or_recover};
use mycena_l0_facade::protocol::IDENTIFY_PROTOCOL;
use mycena_l0_facade::rendezvous::{verify_rendezvous_proof, RendezvousProof};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a rendezvous registration stays valid without renewal. Nodes
/// re-register every 45 s while discovery is on.
pub const RENDEZVOUS_LEASE: Duration = Duration::from_secs(10 * 60);

/// Upper bound on opted-in peers, so signed registrations from freshly
/// generated keys cannot grow relay memory without limit.
pub const MAX_RENDEZVOUS_PEERS: usize = 4096;

/// Peer id → time of the last valid registration.
pub type RendezvousLeases = HashMap<String, Instant>;

#[derive(Clone)]
pub struct StatusState {
    pub peer_id: String,
    pub connections: Arc<AtomicU64>,
    pub reservations: Arc<AtomicU64>,
    pub connected_peers: Arc<RwLock<HashSet<String>>>,
    pub rendezvous_opt_in: Arc<RwLock<RendezvousLeases>>,
    pub started: Instant,
    pub version: &'static str,
    /// When set, `/status` requires `Authorization: Bearer`. Health stays public.
    pub status_token: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Compares the bearer token without leaking length or content through timing:
/// both sides are hashed to fixed-size digests (blake3's `Hash` eq is constant-time).
fn bearer_ok(headers: &axum::http::HeaderMap, expected: &str) -> bool {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| blake3::hash(t.trim().as_bytes()) == blake3::hash(expected.as_bytes()))
}

fn lease_live(registered: &Instant, now: Instant) -> bool {
    now.saturating_duration_since(*registered) < RENDEZVOUS_LEASE
}

pub fn status_router(state: StatusState) -> Router {
    Router::new()
        .route("/", get(health))
        .route("/health", get(health))
        .route("/status", get(status))
        .route("/rendezvous", get(rendezvous))
        .route("/rendezvous/register", post(rendezvous_register))
        .route("/rendezvous/unregister", post(rendezvous_unregister))
        .with_state(state)
}

async fn health(State(s): State<StatusState>) -> Json<serde_json::Value> {
    Json(json!({
        "ok": true,
        "version": s.version,
    }))
}

async fn status(
    State(s): State<StatusState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if let Some(token) = &s.status_token {
        if !bearer_ok(&headers, token) {
            return Err(StatusCode::UNAUTHORIZED);
        }
    } else {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(json!({
        "status": "ok",
        "peer_id": s.peer_id,
        "connections": s.connections.load(Ordering::Relaxed),
        "reservations": s.reservations.load(Ordering::Relaxed),
        "uptime_secs": s.started.elapsed().as_secs(),
        "version": s.version,
        "wire_protocol": IDENTIFY_PROTOCOL,
    })))
}

async fn rendezvous(State(s): State<StatusState>) -> Json<serde_json::Value> {
    let now = Instant::now();
    let connected = read_rwlock_or_recover(&s.connected_peers, "relay connected_peers");
    let opt_in = read_rwlock_or_recover(&s.rendezvous_opt_in, "relay rendezvous_opt_in");
    let peers: Vec<String> = connected
        .iter()
        .filter(|p| opt_in.get(*p).is_some_and(|t| lease_live(t, now)))
        .cloned()
        .collect();
    Json(json!({ "peers": peers }))
}

/// Registers a signed opt-in. Only peers that are connected to this relay right
/// now are accepted (the public list only ever shows connected peers anyway; a
/// node that registers before its libp2p connection is up succeeds on its next
/// 45 s renewal). Returns 409 when not connected and 503 when the table is full.
async fn rendezvous_register(
    State(s): State<StatusState>,
    Json(body): Json<RendezvousProof>,
) -> StatusCode {
    let Ok(peer_id) = verify_rendezvous_proof(&body, true, now_ms()) else {
        return StatusCode::UNAUTHORIZED;
    };
    if !read_rwlock_or_recover(&s.connected_peers, "relay connected_peers").contains(&peer_id) {
        return StatusCode::CONFLICT;
    }
    let now = Instant::now();
    let mut leases = write_rwlock_or_recover(&s.rendezvous_opt_in, "relay rendezvous_opt_in");
    if !leases.contains_key(&peer_id) && leases.len() >= MAX_RENDEZVOUS_PEERS {
        leases.retain(|_, t| lease_live(t, now));
        if leases.len() >= MAX_RENDEZVOUS_PEERS {
            return StatusCode::SERVICE_UNAVAILABLE;
        }
    }
    leases.insert(peer_id, now);
    StatusCode::NO_CONTENT
}

async fn rendezvous_unregister(
    State(s): State<StatusState>,
    Json(body): Json<RendezvousProof>,
) -> StatusCode {
    match verify_rendezvous_proof(&body, false, now_ms()) {
        Ok(peer_id) => {
            write_rwlock_or_recover(&s.rendezvous_opt_in, "relay rendezvous_opt_in")
                .remove(&peer_id);
            StatusCode::NO_CONTENT
        }
        Err(_) => StatusCode::UNAUTHORIZED,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use libp2p::identity::Keypair;
    use mycena_l0_facade::rendezvous::sign_rendezvous_proof;
    use tower::ServiceExt;

    const TOKEN: &str = "test-token-not-for-prod";

    fn test_state() -> StatusState {
        StatusState {
            peer_id: "relay".into(),
            connections: Arc::new(AtomicU64::new(0)),
            reservations: Arc::new(AtomicU64::new(0)),
            connected_peers: Arc::new(RwLock::new(HashSet::new())),
            rendezvous_opt_in: Arc::new(RwLock::new(HashMap::new())),
            started: Instant::now(),
            version: "test",
            status_token: Some(TOKEN.into()),
        }
    }

    async fn call(s: &StatusState, req: Request<Body>) -> (StatusCode, serde_json::Value) {
        let resp = status_router(s.clone()).oneshot(req).await.unwrap();
        let code = resp.status();
        let bytes = to_bytes(resp.into_body(), 64 * 1024).await.unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (code, json)
    }

    fn get(path: &str) -> Request<Body> {
        Request::get(path).body(Body::empty()).unwrap()
    }

    fn register(kp: &Keypair) -> Request<Body> {
        let proof = sign_rendezvous_proof(kp, true, now_ms()).unwrap();
        Request::post("/rendezvous/register")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&proof).unwrap()))
            .unwrap()
    }

    fn connect(s: &StatusState, kp: &Keypair) -> String {
        let id = kp.public().to_peer_id().to_string();
        write_rwlock_or_recover(&s.connected_peers, "t").insert(id.clone());
        id
    }

    #[test]
    fn unsigned_register_is_rejected() {
        let fake = RendezvousProof {
            peer_id: "12D3KooWinject".into(),
            public_key_hex: String::new(),
            ts_ms: now_ms(),
            signature_hex: String::new(),
        };
        assert!(verify_rendezvous_proof(&fake, true, now_ms()).is_err());
    }

    #[tokio::test]
    async fn health_is_public() {
        let (code, body) = call(&test_state(), get("/health")).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(body["ok"], true);
    }

    #[tokio::test]
    async fn status_requires_the_exact_token() {
        let s = test_state();
        assert_eq!(call(&s, get("/status")).await.0, StatusCode::UNAUTHORIZED);
        let wrong = Request::get("/status")
            .header("authorization", "Bearer test-token-not-for-pro")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(&s, wrong).await.0, StatusCode::UNAUTHORIZED);
        let right = Request::get("/status")
            .header("authorization", format!("Bearer {TOKEN}"))
            .body(Body::empty())
            .unwrap();
        let (code, body) = call(&s, right).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(body["peer_id"], "relay");
    }

    #[tokio::test]
    async fn status_is_closed_without_a_configured_token() {
        let mut s = test_state();
        s.status_token = None;
        let req = Request::get("/status")
            .header("authorization", "Bearer anything")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(&s, req).await.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn connected_signed_peer_is_listed() {
        let s = test_state();
        let kp = Keypair::generate_ed25519();
        let id = connect(&s, &kp);
        assert_eq!(call(&s, register(&kp)).await.0, StatusCode::NO_CONTENT);
        let (_, body) = call(&s, get("/rendezvous")).await;
        assert_eq!(body["peers"], json!([id]));
    }

    #[tokio::test]
    async fn unconnected_peer_cannot_register() {
        let s = test_state();
        let kp = Keypair::generate_ed25519();
        assert_eq!(call(&s, register(&kp)).await.0, StatusCode::CONFLICT);
        assert!(read_rwlock_or_recover(&s.rendezvous_opt_in, "t").is_empty());
    }

    #[tokio::test]
    async fn opted_out_or_expired_peers_are_not_listed() {
        let s = test_state();
        let a = Keypair::generate_ed25519();
        let b = Keypair::generate_ed25519();
        connect(&s, &a);
        let b_id = connect(&s, &b);
        call(&s, register(&a)).await;
        call(&s, register(&b)).await;
        // Unregister a; expire b's lease.
        let proof = sign_rendezvous_proof(&a, false, now_ms()).unwrap();
        let unreg = Request::post("/rendezvous/unregister")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&proof).unwrap()))
            .unwrap();
        assert_eq!(call(&s, unreg).await.0, StatusCode::NO_CONTENT);
        if let Some(t) = Instant::now().checked_sub(RENDEZVOUS_LEASE + Duration::from_secs(1)) {
            write_rwlock_or_recover(&s.rendezvous_opt_in, "t").insert(b_id, t);
            let (_, body) = call(&s, get("/rendezvous")).await;
            assert_eq!(body["peers"], json!([]));
        }
    }

    #[tokio::test]
    async fn full_table_rejects_new_peers_but_renews_existing() {
        let s = test_state();
        let known = Keypair::generate_ed25519();
        let known_id = connect(&s, &known);
        {
            let mut leases = write_rwlock_or_recover(&s.rendezvous_opt_in, "t");
            leases.insert(known_id, Instant::now());
            for i in 1..MAX_RENDEZVOUS_PEERS {
                leases.insert(format!("filler-{i}"), Instant::now());
            }
        }
        let newcomer = Keypair::generate_ed25519();
        connect(&s, &newcomer);
        assert_eq!(
            call(&s, register(&newcomer)).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(call(&s, register(&known)).await.0, StatusCode::NO_CONTENT);
    }
}
