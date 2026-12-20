// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Mycena Project
//! MeshCoin gossip scope must be identical on every host.
//!
//! Desktop and CLI once published on `mycena/coin` while nodes subscribed to
//! `mycena/coin/v1`; `Scope::matches` is exact, so those transfers reached nobody.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mycena_core::protocol::COIN_GOSSIP_SCOPE;
use mycena_core::transport::Scope;
use mycena_node::SYSTEM_SCOPES;

#[test]
fn nodes_subscribe_to_the_coin_scope() {
    assert!(SYSTEM_SCOPES.contains(&COIN_GOSSIP_SCOPE));
    assert!(Scope(COIN_GOSSIP_SCOPE.to_string()).matches(COIN_GOSSIP_SCOPE));
    // The old desktop/CLI scope does not match: this is the bug being guarded.
    assert!(!Scope("mycena/coin".to_string()).matches(COIN_GOSSIP_SCOPE));
}

#[test]
fn hosts_use_the_shared_coin_scope_constant() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for host in [
        "mycena-ffi/src/lib.rs",
        "mycena-desktop/src/lib.rs",
        "mycena-cli/src/node_boot.rs",
    ] {
        let path = crates.join(host);
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue; // host crate not present in this checkout
        };
        assert!(
            !src.contains("\"mycena/coin"),
            "{host} hard-codes a coin scope; use protocol::COIN_GOSSIP_SCOPE"
        );
        assert!(
            src.contains("COIN_GOSSIP_SCOPE"),
            "{host} must publish MeshCoin on protocol::COIN_GOSSIP_SCOPE"
        );
    }
}
