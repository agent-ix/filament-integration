// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Admission and replay must agree before any business call.

use super::*;

/// Keep the forged event self-consistent, including the key derived from
/// the malformed occurrence, so a key mismatch cannot mask the defect.
fn reject_live_and_replayed(approved: Approval) {
    let root = tempfile::tempdir().unwrap();
    let mut adapter = fresh(root.path());
    let decision = &approved.recommendation;
    let matched = grant_for(decision["receiver"].clone());
    assert!(
        matches!(
            adapter.authorize(decision, &approved, &matched, Instant(3)),
            Err(EffectFault::InvalidInput)
        ),
        "{approved:?}"
    );
    assert!(adapter.history().is_empty());
    assert_eq!(adapter.transport_calls(), 0);
    admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .unwrap(),
    );
    let first = &adapter.history()[0];
    let mut event: Value = serde_json::from_slice(&first.bytes).unwrap();
    let tuple = json!([ADAPTER, approved.occurrence, "counter.increment"]);
    let key = String::from_utf8(canonical(&tuple)).unwrap();
    event["key"] = json!(key);
    event["request"]["identity"] = json!(key);
    event["request"]["arguments"] = decision["arguments"].clone();
    event["grant"] = json!(matched);
    event["approval"] = json!(approved);
    let path = root.path().join(&first.name);
    drop(adapter);
    std::fs::write(&path, canonical(&event)).unwrap();
    assert!(matches!(
        EffectAdapter::open_existing(root.path(), manifest(), limits()),
        Err(EffectFault::InvalidHistory)
    ));
}

#[test]
#[trace("FSpec-FR-287-AC-2", "FSpec-FR-287-AC-6", "FSpec-FR-182-AC-9")]
fn malformed_occurrences_never_acquire_a_dispatchable_key() {
    for (pointer, invalid) in [
        ("/instance/kind", json!("attempt")),
        ("/instance/authority", json!("")),
        ("/instance/identity", json!([])),
        ("/result/identity", json!("")),
        ("/result/authority", json!("")),
    ] {
        let mut value = json!(approval());
        *value["occurrence"].pointer_mut(pointer).unwrap() = invalid;
        reject_live_and_replayed(serde_json::from_value(value).unwrap());
    }

    let root = tempfile::tempdir().unwrap();
    let mut adapter = fresh(root.path());
    let mut keys = Vec::new();
    for bytes in [vec![0, 255, 128], vec![0, 254, 128]] {
        let mut approved = approval();
        approved.occurrence.instance.identity = bytes.clone();
        let (key, retry) = admitted(
            adapter
                .authorize(&recommendation(), &approved, &grant(), Instant(3))
                .unwrap(),
        );
        assert!(!retry);
        let tuple: Value = serde_json::from_str(&key).unwrap();
        assert_eq!(tuple[1]["instance"]["identity"], json!(bytes));
        keys.push(key);
    }
    assert_ne!(keys[0], keys[1]);
    drop(adapter);
    assert_eq!(reopen(root.path()).history().len(), 2);
}

#[test]
#[trace("FSpec-FR-182-AC-3")]
fn matching_approval_does_not_admit_an_incomplete_recommendation() {
    for field in ["node", "role", "instance"] {
        let mut approved = approval();
        approved
            .recommendation
            .as_object_mut()
            .unwrap()
            .remove(field);
        reject_live_and_replayed(approved);
    }
    for (name, value) in [
        ("node", json!("")),
        ("role", json!(false)),
        ("instance", json!("01")),
        ("instance", json!("-1")),
        ("receiver", json!({})),
        ("receiver", json!({"identity":"636f756e746572"})),
        ("receiver", json!({"type":"boolean","value":true})),
        ("actor", json!({})),
        ("arguments", json!([{"type":"integer","value":"x"}])),
        ("unknown", json!(true)),
    ] {
        let mut approved = approval();
        approved.recommendation[name] = value;
        reject_live_and_replayed(approved);
    }
}

#[test]
#[trace("FSpec-FR-835-AC-1", "FSpec-FR-182-AC-9")]
fn reopen_requires_the_committed_object_spelling_of_a_pending_entry() {
    let root = tempfile::tempdir().unwrap();
    let mut adapter = fresh(root.path());
    admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .unwrap(),
    );
    let path = root.path().join("000000.json");
    let original = std::fs::read(&path).unwrap();
    drop(adapter);
    assert_eq!(reopen(root.path()).history()[0].bytes, original);

    let mut pending: Value = serde_json::from_slice(&original).unwrap();
    let entry = &pending["entry"];
    assert!(entry.is_object());
    pending["entry"] = json!([
        entry["operation"],
        entry["effect"],
        entry["scope"],
        entry["rights"],
        entry["approvers"],
        entry["observer"]
    ]);
    let positional = canonical(&pending);
    assert!(positional.len() < original.len());
    std::fs::write(&path, &positional).unwrap();
    assert!(matches!(
        EffectAdapter::open_existing(root.path(), manifest(), limits()),
        Err(EffectFault::InvalidHistory)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), positional);
}

#[test]
#[trace("FSpec-FR-182-AC-3", "FSpec-FR-182-AC-12", "FSpec-FR-182-AC-13")]
fn reopen_cannot_reassign_the_observer_of_a_delivered_or_compensating_request() {
    for compensating in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let mut adapter = fresh(root.path());
        let authorize = if compensating {
            EffectAdapter::authorize_compensation
        } else {
            EffectAdapter::authorize
        };
        let (key, _) = admitted(
            authorize(
                &mut adapter,
                &recommendation(),
                &approval(),
                &grant(),
                Instant(3),
            )
            .unwrap(),
        );
        delivered(
            adapter
                .dispatch(&key, &mut LocalTransport::new(5), Instant(5))
                .unwrap(),
        );
        let original = history_bytes(&adapter);
        drop(adapter);
        let mut changed = manifest_value();
        changed["operations"][0]["observer"] = json!("replacement");
        let replacement = EffectAdapterManifest::admit(&canonical(&changed), 131_072).unwrap();
        assert!(matches!(
            EffectAdapter::open_existing(root.path(), replacement, limits()),
            Err(EffectFault::InvalidHistory)
        ));
        assert_eq!(history_bytes(&reopen(root.path())), original);
    }
}

#[test]
#[trace("FSpec-FR-182-AC-4", "FSpec-FR-182-AC-10", "FSpec-FR-835-AC-3")]
fn lost_reply_after_effect_commit_reconciles_the_original_acknowledgement() {
    struct DropReply(LocalTransport);
    impl EffectTransport for DropReply {
        fn send(&mut self, request: &EffectRequest) -> Result<TransportAnswer, TransportFault> {
            assert!(matches!(
                self.0.send(request)?,
                TransportAnswer::Acknowledged(_)
            ));
            Err(TransportFault)
        }
    }
    let root = tempfile::tempdir().unwrap();
    let mut transport = LocalTransport::new(5);
    let mut adapter = fresh(root.path());
    let (key, _) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .unwrap(),
    );
    assert_eq!(
        adapter
            .dispatch(&key, &mut DropReply(transport.clone()), Instant(5))
            .unwrap(),
        DeliveryOutcome::UncertainDelivery
    );
    let original = transport.0.borrow().held[&key].decided.clone().unwrap();
    assert_eq!(transport.applied(), 1);
    drop(adapter);
    let mut adapter = reopen(root.path());
    let result = delivered(adapter.dispatch(&key, &mut transport, Instant(6)).unwrap());
    assert_eq!(result.receipt.transport_receipt, original);
    assert_eq!(
        transport.0.borrow().held[&key].content,
        canonical(&json!(result.receipt.effect_request))
    );
    assert_eq!(transport.calls(), 2);
    assert_eq!(transport.applied(), 1);
}
