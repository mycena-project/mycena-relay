# Relay architecture

```
 Mycena node ──Noise/TCP or QUIC :4001──┐
                                        ├─► mycena-relay (Fly.io, fra, 1 machine)
 Mycena node ──Noise/TCP or QUIC :4001──┘      ├─ Circuit Relay v2 (reservations, circuits)
                                               ├─ Kademlia (server mode)
                                               ├─ identify, ping
                                               └─ HTTP :8080 (/health, /status, /rendezvous)
```

- **Code:** `crates/mycena-relay/src/main.rs` (swarm, limits) and
  `crates/mycena-relay/src/status_http.rs` (HTTP). It depends on
  `mycena-l0-facade` / `mycena-l1-facade` for protocol IDs, keypair loading and
  rendezvous proofs.
- **Identity:** a persistent libp2p keypair on the Fly volume (`/data/identity`),
  encrypted with `MYCENA_STORAGE_KEY`.
- **Clients** find the relay through the embedded bootstrap list in the Mycena
  repo (`crates/mycena-core/src/standard_bootstrap.rs`, slot `eu-fly`).
- **Deploy:** `deploy/relay/` and `scripts/deploy-relay-fly.sh`.

The rest of the workspace in this repository is a mirror of the Mycena app
crates; see the README for why. App architecture is documented in
[Mycena docs/architecture.md](https://github.com/mycena-project/Mycena/blob/main/docs/architecture.md).
