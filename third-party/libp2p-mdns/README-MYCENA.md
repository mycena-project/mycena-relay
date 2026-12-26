# Mycena patch — libp2p-mdns 0.48.0

Vendored from crates.io with one change in `src/behaviour.rs`:

- mDNS runs only on interfaces that support multicast and are not point-to-point
  (`iface_filter::is_mdns_capable`, via `getifaddrs` on Unix). Upstream starts an
  mDNS instance on every non-loopback IPv4 address, including Android's mobile
  data interface (`rmnet*`). There it sent queries over the cellular radio while
  the phone was on Wi-Fi, and a second socket re-processed every Wi-Fi mDNS
  packet (Pixel 6 diagnostics, 2026-12-26).

On non-Unix targets the filter accepts every interface (upstream behaviour).

Wired via `[patch.crates-io]` in the workspace `Cargo.toml`. Upstream PR candidate
for rust-libp2p.

**License:** MIT (upstream `libp2p-mdns`); see [LICENSE](./LICENSE). Mycena's
workspace is AGPL-3.0-or-later; this vendored crate remains MIT.
