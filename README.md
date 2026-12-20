<p align="center">
  <img src="docs/assets/mycena-banner.png" alt="Mycena — the everyday messenger that keeps working when the network doesn't" width="100%">
</p>

# Mycena Relay

> **Early Beta — expect bugs.** This public repository builds and deploys the bootstrap relay used by [Mycena](https://github.com/mycena-project/Mycena) clients. It carries a **mirror of the whole Mycena Rust workspace** (see below), but only `crates/mycena-relay` is built and deployed from here.

[![License: AGPL v3](https://img.shields.io/badge/License-AGPL%20v3-blue.svg)](LICENSE)
[![Mycena Relay CI](https://github.com/mycena-project/mycena-relay/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mycena-project/mycena-relay/actions/workflows/ci.yml)

**Mycena Relay** is the Internet-facing libp2p circuit relay and rendezvous service that helps Mycena nodes find each other across NAT — a bootstrap aid, not a central message server. Message content stays end-to-end encrypted on the mesh; the relay sees connection metadata only.

**This is not a replacement for emergency services.**

- Live endpoint: `mycena-relay.fly.dev` (Frankfurt region)
- Main app repository: [mycena-project/Mycena](https://github.com/mycena-project/Mycena)

## What this repo contains

This tree is a **full mirror of the Mycena Rust workspace** (all crates, including app, desktop, MeshCoin, simulator and mini-apps, plus `Cargo.lock` and `third-party/`), copied from the main repo with `scripts/sync-relay-repo.sh` in Mycena. Only the `mycena-relay` binary is built for production; the other crates are here because the relay depends on `mycena-core` / `mycena-node` through path dependencies and the workspace must resolve. **The source of truth for every crate, including `mycena-relay`, is the Mycena repo:** change code there, then sync. Deploy configuration lives under `deploy/relay/` (Fly.io).

### Single point of failure

`mycena-relay.fly.dev` is currently the **only** operated bootstrap relay (one 256 MB machine, one maintainer). If it is down, phones on different networks cannot find each other through the internet; LAN, Bluetooth and QR invites keep working. See `docs/RELAY_OPERATOR_GUIDE.md` in the Mycena repo for running another relay.

### What the relay can see

The relay sees IP addresses and libp2p peer IDs of connected nodes, never message content. `GET /rendezvous` is **public by design**: it lists the peer IDs of nodes that explicitly opted in to rendezvous discovery (signed registration) and are connected right now, so other nodes can find them. Nodes that did not opt in are not listed.

## Run locally

```bash
cargo run -p mycena-relay
```

Health check: `curl -s http://localhost:8080/health`

## Deploy (Fly.io)

The project relay runs as a single small machine on Fly.io in Frankfurt: `mycena-relay.fly.dev`.

```bash
bash scripts/deploy-relay-fly.sh
```

A `v*.*.*` tag runs the same script from [`.github/workflows/deploy.yml`](.github/workflows/deploy.yml). Prefer that path: a tag ties the running relay to a commit. (Releases v1 and v2 on Fly were deployed by hand.) Setup details: [deploy/relay/README.md](deploy/relay/README.md).

### Cost guard

Fly.io has no hard spending cap. The relay is kept to about **4–5 USD per month**: one `shared-cpu-1x` machine with 256 MB, one 1 GB volume and one dedicated IPv4. [`scripts/fly-budget-guard.sh`](scripts/fly-budget-guard.sh) checks that footprint after every deploy and weekly from [`.github/workflows/fly-budget-guard.yml`](.github/workflows/fly-budget-guard.yml), and scales extra machines back to one.

### Run your own relay (AGPL-3.0)

You may deploy a **public bootstrap relay** for your community. Mycena Relay is licensed under **[AGPL-3.0-or-later](LICENSE)** — if you modify and operate it as a network service, you must offer corresponding source to users.

1. Fork or clone this repo.
2. Follow [deploy/relay/fly.toml](deploy/relay/fly.toml) and [deploy/relay/README.md](deploy/relay/README.md).
3. **Required:** set a stable identity before the first production deploy:
   ```bash
   fly secrets set MYCENA_STORAGE_KEY="$(openssl rand -hex 32)" -a mycena-relay
   ```
   Without `MYCENA_STORAGE_KEY`, the libp2p **peer ID changes on every deploy** and clients lose bootstrap.
4. Point Mycena clients at your relay address (update bootstrap config in the main [Mycena](https://github.com/mycena-project/Mycena) app if needed).

The Mycena project operates `mycena-relay.fly.dev` as a convenience bootstrap; it is not required for LAN-only mesh use.

## Architecture role

```
Mycena App ──► relay circuit (/p2p-circuit) ──► Mycena App
                      │
                      └── rendezvous HTTP API (opt-in peer hints)
```

- **Not** a store-and-forward message hub — nodes relay for each other
- **Does** provide NAT traversal and optional rendezvous registration
- **AGPL note:** if you modify and operate this relay publicly, you must offer corresponding source to users per [LICENSE](LICENSE)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Security issues: [private vulnerability reporting](https://github.com/mycena-project/Mycena/security/advisories/new) — [SECURITY.md](SECURITY.md).

## License

Copyright (C) 2026 the Mycena authors, see [NOTICE](NOTICE).

Licensed under [GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later).

Dependency advisories and why the remaining ones do not affect the relay: see [docs/DEPENDENCY_RISK.md](https://github.com/mycena-project/Mycena/blob/main/docs/DEPENDENCY_RISK.md) in the main repo.
