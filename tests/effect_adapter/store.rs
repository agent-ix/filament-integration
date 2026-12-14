// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Interruption and ordered admission of the effect adapter's durable events.

use super::*;
use std::fs;

fn pending(root: &std::path::Path) -> String {
    admitted(
        fresh(root)
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    )
    .0
}

#[test]
#[trace("FSpec-FR-182-AC-4", "FSpec-FR-182-AC-10")]
fn reopen_discards_an_unpublished_dispatch_and_reconciles_a_published_link_once() {
    let root = tempfile::tempdir().expect("owned output");
    let key = pending(root.path());
    let temp = root.path().join(".000001.json.tmp");
    fs::write(&temp, br#"{"event":"dispatching","#).expect("interrupted write before publication");
    let mut transport = LocalTransport::new(6).gated();
    let published = {
        let mut adapter = reopen(root.path());
        assert!(!temp.exists());
        assert_eq!(adapter.history().len(), 1);
        assert_eq!(adapter.transport_calls(), 0);
        assert_eq!(
            adapter.dispatch(&key, &mut transport, Instant(5)).unwrap(),
            DeliveryOutcome::UncertainDelivery
        );
        history_bytes(&adapter)
    };
    fs::hard_link(root.path().join("000001.json"), &temp).expect("interruption after publication");
    let recovered = reopen(root.path());
    assert!(!temp.exists());
    assert_eq!(history_bytes(&recovered), published);
    assert_eq!(recovered.transport_calls(), 1);
    assert_eq!(
        recovered.outcome(&key).unwrap(),
        DeliveryOutcome::UncertainDelivery
    );
    drop(recovered);
    let mut adapter = reopen(root.path());
    assert_eq!(history_bytes(&adapter), published);
    assert_eq!(transport.calls(), 1);
    transport.release();
    let receipt = delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(7))
            .expect("reconcile"),
    );
    assert_eq!(receipt.receipt.transport_receipt.request, key);
    assert_eq!(transport.applied(), 1);
    assert_eq!(transport.calls(), 2);
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn reopen_refuses_an_unrelated_temporary_even_with_identical_bytes() {
    let root = tempfile::tempdir().expect("owned output");
    pending(root.path());
    let event = root.path().join("000000.json");
    let temp = root.path().join(".000000.json.tmp");
    let pending = fs::read(&event).unwrap();
    fs::write(&temp, &pending).unwrap();
    assert!(matches!(
        EffectAdapter::open_existing(root.path(), manifest(), limits()),
        Err(EffectFault::InvalidHistory)
    ));
    assert_eq!(fs::read(event).unwrap(), pending);
    assert_eq!(fs::read(temp).unwrap(), pending);
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn reopen_checks_the_first_pending_before_reading_an_oversized_later_document() {
    let root = tempfile::tempdir().expect("owned output");
    pending(root.path());
    let first = root.path().join("000000.json");
    let size = fs::metadata(&first).unwrap().len();
    let bounded = I11Limits {
        max_history_bytes: size - 1,
        ..limits()
    };
    fs::write(
        root.path().join("000001.json"),
        vec![0; bounded.max_document_bytes as usize + 1],
    )
    .unwrap();
    assert!(matches!(
        EffectAdapter::open_existing(root.path(), manifest(), bounded),
        Err(EffectFault::Limit(I11Limit::HistoryBytes))
    ));
    assert!(matches!(
        EffectAdapter::open_existing(root.path(), manifest(), limits()),
        Err(EffectFault::Limit(I11Limit::DocumentBytes))
    ));
    fs::write(first, b"{}").unwrap();
    assert!(matches!(
        EffectAdapter::open_existing(root.path(), manifest(), limits()),
        Err(EffectFault::Decode(_))
    ));
}
