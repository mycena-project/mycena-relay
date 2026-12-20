# Relay security notes

This page covers the **bootstrap relay** only. End-to-end encryption, the Double
Ratchet, groups and mini-apps are documented in the main repository:
[Mycena docs/SECURITY.md](https://github.com/mycena-project/Mycena/blob/main/docs/SECURITY.md)
and [THREAT_MODEL.md](https://github.com/mycena-project/Mycena/blob/main/docs/THREAT_MODEL.md).

## What the relay is

A libp2p node (`crates/mycena-relay`) that offers Circuit Relay v2, Kademlia
(server mode), identify and ping on port 4001 (TCP + QUIC), plus a small HTTP
surface on port 8080 (TLS terminated by Fly on 443).

Connections use Noise; the relay never sees message plaintext.

## What the relay sees

- IP addresses, ports and libp2p peer IDs of every connected node.
- Which peers reserve circuits and which peers talk to each other through it
  (source and destination peer ID, duration, bytes).
- Logs: peer IDs are logged at `debug` level only. Production runs with
  `RUST_LOG=info`. Fly keeps platform logs; retention is not yet audited
  (see `docs/PRIVACY_ROADMAP.md` in the Mycena repo).

## HTTP endpoints

| Endpoint | Access | Content |
|---|---|---|
| `GET /`, `GET /health` | public | `ok`, version |
| `GET /status` | bearer token (`MYCENA_RELAY_STATUS_TOKEN`, ≥16 chars, compared in constant time); 401 if unset | counts, peer id, uptime |
| `GET /rendezvous` | **public by design** | peer IDs that opted in to rendezvous discovery **and** are connected now |
| `POST /rendezvous/register`, `/unregister` | signed proof from the peer's libp2p key; register only while connected to the relay (409 otherwise) | adds/removes the caller (10-minute lease, renewed every 45 s by nodes; at most 4096 peers, 503 when full) |

Known weaknesses:

- `/rendezvous` can be scraped by anyone. Only opted-in peers appear, but an
  observer can track when they are online. The opt-in UI must say so.
- Rendezvous proofs have no nonce; a captured proof can be replayed for up to
  5 minutes (it can only (un)register the same peer, and only while that peer
  is connected).
- No HTTP rate limiting on port 8080.

## Abuse limits

- Reservations: 1024 total, 4 per peer, 1 h; rate-limited to 30 per peer per
  2 min and 60 per IP per minute.
- Circuits: 1024 total, 16 per peer, 5 min, 10 MiB each; same rate limits per
  source peer / IP.
- Idle connections close after 120 s.

The relay runs on one 256 MB machine, so a determined attacker with many IPs can
still exhaust it. It is a **single point of failure** for internet bootstrap
today.

## Reporting

See [SECURITY.md](../SECURITY.md) in the repository root.
