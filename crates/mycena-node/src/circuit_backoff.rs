// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Mycena Project
//! Per-target backoff for relay circuit dials.
//!
//! Without it, a phone holding a relay reservation re-dialed an offline contact
//! through the relay every 5 s, forever. Each attempt is a tiny packet, but on
//! mobile data every packet keeps the radio awake for seconds, so the radio
//! never slept. Attempts now back off per target (15 s doubling to 10 min) and
//! reset on success, on a new dial request for that target and on a network change.

use libp2p::PeerId;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Delay before the second attempt to the same target.
pub const CIRCUIT_BACKOFF_INITIAL: Duration = Duration::from_secs(15);
/// Upper bound between attempts to an unreachable target.
pub const CIRCUIT_BACKOFF_MAX: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy)]
struct Entry {
    next_at: Instant,
    delay: Duration,
}

#[derive(Debug, Default)]
pub struct CircuitDialBackoff {
    entries: HashMap<PeerId, Entry>,
    /// Round-robin start index into the target list, so one unreachable
    /// contact does not starve the others.
    cursor: usize,
}

impl CircuitDialBackoff {
    /// True if `peer` may be dialed now (never tried, or its backoff elapsed).
    pub fn is_due(&self, peer: &PeerId, now: Instant) -> bool {
        self.entries.get(peer).is_none_or(|e| now >= e.next_at)
    }

    /// Records a dial attempt and schedules the next one.
    pub fn record_attempt(&mut self, peer: PeerId, now: Instant) {
        let delay = self
            .entries
            .get(&peer)
            .map(|e| (e.delay * 2).min(CIRCUIT_BACKOFF_MAX))
            .unwrap_or(CIRCUIT_BACKOFF_INITIAL);
        self.entries.insert(
            peer,
            Entry {
                next_at: now + delay,
                delay,
            },
        );
    }

    /// Forget the backoff for one target (connected, or the user asked to dial it).
    pub fn reset(&mut self, peer: &PeerId) {
        self.entries.remove(peer);
    }

    /// Forget all backoffs (new network: old failures say nothing).
    pub fn reset_all(&mut self) {
        self.entries.clear();
    }

    /// Picks the first due target starting at the round-robin cursor and
    /// advances the cursor past it.
    pub fn pick<'a, T>(
        &mut self,
        candidates: &'a [(PeerId, T)],
        now: Instant,
    ) -> Option<&'a (PeerId, T)> {
        if candidates.is_empty() {
            return None;
        }
        let n = candidates.len();
        let start = self.cursor % n;
        for offset in 0..n {
            let idx = (start + offset) % n;
            if self.is_due(&candidates[idx].0, now) {
                self.cursor = idx + 1;
                return Some(&candidates[idx]);
            }
        }
        None
    }

    #[cfg(test)]
    fn delay_of(&self, peer: &PeerId) -> Option<Duration> {
        self.entries.get(peer).map(|e| e.delay)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn peer() -> PeerId {
        libp2p::identity::Keypair::generate_ed25519()
            .public()
            .to_peer_id()
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let mut b = CircuitDialBackoff::default();
        let p = peer();
        let now = Instant::now();
        assert!(b.is_due(&p, now));
        let mut expected = CIRCUIT_BACKOFF_INITIAL;
        for _ in 0..12 {
            b.record_attempt(p, now);
            assert_eq!(b.delay_of(&p), Some(expected));
            expected = (expected * 2).min(CIRCUIT_BACKOFF_MAX);
        }
        assert_eq!(b.delay_of(&p), Some(CIRCUIT_BACKOFF_MAX));
    }

    #[test]
    fn not_due_until_the_delay_has_passed() {
        let mut b = CircuitDialBackoff::default();
        let p = peer();
        let now = Instant::now();
        b.record_attempt(p, now);
        assert!(!b.is_due(&p, now + Duration::from_secs(14)));
        assert!(b.is_due(&p, now + CIRCUIT_BACKOFF_INITIAL));
    }

    #[test]
    fn reset_makes_a_target_due_again() {
        let mut b = CircuitDialBackoff::default();
        let (p, q) = (peer(), peer());
        let now = Instant::now();
        b.record_attempt(p, now);
        b.record_attempt(q, now);
        b.reset(&p);
        assert!(b.is_due(&p, now));
        assert!(!b.is_due(&q, now));
        b.reset_all();
        assert!(b.is_due(&q, now));
    }

    #[test]
    fn pick_rotates_and_skips_targets_in_backoff() {
        let mut b = CircuitDialBackoff::default();
        let targets = vec![(peer(), "a"), (peer(), "b"), (peer(), "c")];
        let now = Instant::now();
        let mut order = Vec::new();
        for _ in 0..3 {
            let (p, name) = *b.pick(&targets, now).expect("due target");
            b.record_attempt(p, now);
            order.push(name);
        }
        assert_eq!(order, ["a", "b", "c"], "every contact gets a turn");
        assert!(b.pick(&targets, now).is_none(), "all in backoff → no dial");
        assert!(b.pick(&targets, now + CIRCUIT_BACKOFF_INITIAL).is_some());
    }
}
