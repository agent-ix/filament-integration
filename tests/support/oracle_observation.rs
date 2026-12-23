// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mechanical observation shared by the host and generated native test.

/// Preserve the typed semantic result, losses and any caller-selected source
/// data without exposing execution counters or internal charge events.
pub fn snapshot<T: std::fmt::Debug, L: std::fmt::Debug>(outcome: &T, losses: &L) -> String {
    format!("{:?}", (outcome, losses))
}
