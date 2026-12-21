// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Mycena Project
//! The Android host keeps a JVM fallback copy of the live relay
//! (`RelayBootstrap.kt`). If the relay's IP or peer id changes in
//! `standard_bootstrap.rs` and the copy does not, the fallback path silently
//! dials a dead address. This test keeps both in step.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mycena_core::standard_bootstrap::{
    standard_bootstrap_tcp_ip4_multiaddrs, RELAY_HTTP_ORIGIN, RELAY_PEER_ID,
};

const KOTLIN: &str =
    "android/app/src/main/java/io/github/mycena_project/app/bootstrap/RelayBootstrap.kt";

fn kotlin_const(src: &str, name: &str) -> String {
    let line = src
        .lines()
        .find(|l| l.contains(&format!("const val {name}")))
        .unwrap_or_else(|| panic!("{name} not found in {KOTLIN}"));
    line.split('"').nth(1).expect("string literal").to_string()
}

#[test]
fn android_fallback_matches_live_relays() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(KOTLIN);
    let Ok(src) = std::fs::read_to_string(&path) else {
        return; // mirror checkouts (mycena-relay) carry no android/ tree
    };

    assert_eq!(kotlin_const(&src, "RELAY_PEER_ID"), RELAY_PEER_ID);
    assert_eq!(kotlin_const(&src, "RELAY_HTTP_ORIGIN"), RELAY_HTTP_ORIGIN);

    let body = src
        .split("RELAY_TCP_BASES: List<String> = listOf(")
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .expect("RELAY_TCP_BASES listOf(...)");
    let mut kotlin: Vec<String> = body
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|s| s.replace("$RELAY_PEER_ID", RELAY_PEER_ID))
        .collect();
    let mut rust = standard_bootstrap_tcp_ip4_multiaddrs();
    kotlin.sort();
    rust.sort();
    assert_eq!(
        kotlin, rust,
        "{KOTLIN} RELAY_TCP_BASES must list exactly the live relays' /ip4/ TCP addresses"
    );
}
