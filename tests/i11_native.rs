// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Real store/transport tests for FSpec FR-182 and the closed refund policy.

use filament_integration::i11::{
    Arguments, AuthorityGrant, Decision, EffectRequest, HistoryEvent, I11Attempt, I11Fault,
    I11HistoryStore, I11Limit, I11Limits, I11RefusalReason, IntegerAmount, TransportReceipt,
};
use ix_trace_rs::trace;

fn limits() -> I11Limits {
    I11Limits {
        max_document_bytes: 131_072,
        max_history_bytes: 1_048_576,
        max_history_events: 16,
        max_transport_calls: 2,
    }
}

fn initial() -> I11Attempt {
    let arguments = Arguments {
        amount: IntegerAmount {
            kind: "integer".to_owned(),
            value: "1200".to_owned(),
        },
    };
    I11Attempt {
        manifest: "refund-fixture/1".to_owned(),
        decision: Decision {
            action: "refund:RF1".to_owned(),
            actor: "fixture/operator".to_owned(),
            identity: "decision:D1".to_owned(),
            parameters: arguments.clone(),
            result: "result:R1".to_owned(),
            subject: "order:O1".to_owned(),
            time_ns: "0".to_owned(),
        },
        authority_grant: AuthorityGrant {
            action: "refund:RF1".to_owned(),
            actor: "fixture/operator".to_owned(),
            expiry_ns: "1000".to_owned(),
            rights: vec!["refund".to_owned()],
            scope: "order:O1/refunds".to_owned(),
            subject: "order:O1".to_owned(),
        },
        idempotency_key: r#"["fixture/refund-adapter/1","decision:D1","refund:RF1"]"#.to_owned(),
        effect_request: EffectRequest {
            adapter: "fixture/refund-adapter/1".to_owned(),
            arguments,
            identity: "request:Q1".to_owned(),
            operation: "refund".to_owned(),
        },
        transport_receipt: TransportReceipt {
            adapter: "fixture/refund-adapter/1".to_owned(),
            identity: "receipt:T1".to_owned(),
            kind: "accepted".to_owned(),
            request: "request:Q1".to_owned(),
            time_ns: "1".to_owned(),
        },
        now_ns: "1".to_owned(),
    }
}

fn initial_pending() -> HistoryEvent {
    HistoryEvent::Pending {
        attempt: Box::new(initial()),
    }
}

#[test]
#[trace("FSpec-FR-182-AC-1", "FSpec-FR-329-AC-1", "FSpec-IT-078-SC-01")]
fn pending_is_durable_before_actual_transport_and_receipt_attribution() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let attempt = initial();
    let authorized = store
        .authorize_pending(&attempt)
        .expect("storage")
        .expect("authorization");
    let pending = store.snapshot().expect("actual durable pending");
    assert_eq!(pending.usage.history_events, 1);
    assert_eq!(pending.usage.transport_calls, 0);
    assert_eq!(pending.documents[0].event, initial_pending());
    assert_eq!(
        pending.documents[0].bytes,
        jcs(&serde_json::json!({"event": "pending", "attempt": attempt}))
    );
    assert_eq!(
        std::fs::read(root.path().join("000000.json")).expect("persistent bytes"),
        pending.documents[0].bytes
    );
    let success = store
        .reconcile(authorized)
        .expect("actual isolated transport");
    assert_eq!(success.history.usage.transport_calls, 1);
    assert_eq!(success.history.usage.history_events, 3);
    assert_eq!(
        success
            .history
            .documents
            .iter()
            .map(|entry| &entry.event)
            .collect::<Vec<_>>(),
        vec![
            &initial_pending(),
            &HistoryEvent::TransportCall {
                request: initial().effect_request,
                receipt: initial().transport_receipt
            },
            &HistoryEvent::Received {
                receipt: initial().transport_receipt
            }
        ]
    );
    assert_eq!(success.receipt.decision.identity, "decision:D1");
    assert_eq!(success.receipt.decision.result, "result:R1");
    assert_eq!(success.receipt.effect_request.identity, "request:Q1");
    assert_eq!(success.receipt.transport_receipt.identity, "receipt:T1");
    assert_eq!(success.receipt.lineage, Default::default());
    let canonical = filament_canonical::to_vec(
        &success.receipt_document,
        filament_canonical::Limits::new(16_384),
    )
    .expect("native canonical document");
    assert_eq!(canonical, success.receipt_bytes);
    assert_eq!(
        success.receipt_bytes,
        include_bytes!("fixtures/i11/initial-receipt.expected.json")
    );
    let wire: serde_json::Value = serde_json::from_slice(&canonical).expect("receipt JSON");
    assert_eq!(wire["transport_receipt"]["request"], "request:Q1");
    assert!(wire.get("effect_observation").is_none());
    assert!(wire.get("receipt").is_none());
    assert_eq!(
        success.history.usage.history_bytes,
        success
            .history
            .documents
            .iter()
            .map(|document| u64::try_from(document.bytes.len()).expect("size"))
            .sum::<u64>()
    );
}

#[test]
#[trace("FSpec-FR-182-AC-2", "FSpec-FR-329-AC-2", "FSpec-IT-078-SC-01")]
fn identical_retry_reuses_q1_t1_and_actual_call_history() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let first = store
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorization");
    let first = store.reconcile(first).expect("initial transport");
    let mut retry = initial();
    retry.now_ns = "2".to_owned();
    let retry = store
        .authorize_pending(&retry)
        .expect("storage")
        .expect("retry authorization");
    let retry = store.reconcile(retry).expect("reconciliation");
    assert_eq!(retry.receipt.effect_request, first.receipt.effect_request);
    assert_eq!(
        retry.receipt.transport_receipt,
        first.receipt.transport_receipt
    );
    assert_eq!(retry.receipt.lineage.retries, vec!["2"]);
    assert_eq!(retry.history.usage.transport_calls, 1);
    assert_eq!(retry.history.usage.history_events, 4);
    assert_eq!(
        &retry.history.documents[..3],
        first.history.documents.as_slice()
    );
    assert_eq!(
        retry.history.documents[3].event,
        HistoryEvent::Retry {
            now_ns: "2".to_owned()
        }
    );
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn dropped_pending_store_reopens_from_bytes_and_resumes_same_request() {
    let root = tempfile::tempdir().expect("owned output");
    let before = {
        let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
        let authorized = store
            .authorize_pending(&initial())
            .expect("storage")
            .expect("authorization");
        drop(authorized);
        let snapshot = store.snapshot().expect("durable interruption state");
        assert_eq!(snapshot.usage.transport_calls, 0);
        assert_eq!(snapshot.usage.history_events, 1);
        snapshot
    };
    let mut reopened = I11HistoryStore::open_existing(root.path(), limits())
        .expect("new store from durable output");
    assert_eq!(reopened.snapshot().expect("recovered actual bytes"), before);
    let mut resumed = initial();
    resumed.now_ns = "2".to_owned();
    let resumed = reopened
        .authorize_pending(&resumed)
        .expect("storage")
        .expect("resumed authorization");
    let result = reopened.reconcile(resumed).expect("resumed real transport");
    assert_eq!(result.receipt.effect_request.identity, "request:Q1");
    assert_eq!(result.receipt.transport_receipt.identity, "receipt:T1");
    assert_eq!(result.receipt.lineage.retries, vec!["2"]);
    assert_eq!(result.history.usage.transport_calls, 1);
    assert_eq!(result.history.documents[0], before.documents[0]);
    assert_eq!(
        result
            .history
            .documents
            .iter()
            .filter(|entry| matches!(entry.event, HistoryEvent::Pending { .. }))
            .count(),
        1
    );
}

#[test]
#[trace("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn changed_amount_keeps_original_decision_and_refuses_before_second_call() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let authorized = store
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorization");
    let before = store
        .reconcile(authorized)
        .expect("initial execution")
        .history;
    let mut changed = initial();
    changed.effect_request.arguments.amount.value = "1201".to_owned();
    changed.now_ns = "2".to_owned();
    assert_eq!(changed.decision, initial().decision);
    assert_eq!(changed.authority_grant, initial().authority_grant);
    assert_eq!(changed.idempotency_key, initial().idempotency_key);
    let refusal = match store
        .authorize_pending(&changed)
        .expect("native policy result")
    {
        Err(refusal) => refusal,
        Ok(_) => panic!("changed approved amount authorized"),
    };
    assert_eq!(refusal.reason, I11RefusalReason::ApprovedRequestMismatch);
    assert_eq!(
        refusal.attempt.effect_request.arguments.amount.value,
        "1201"
    );
    assert_eq!(refusal.attempt.decision.parameters.amount.value, "1200");
    assert_eq!(refusal.history, before);
    assert_eq!(refusal.history.usage.transport_calls, 1);
}

#[test]
#[trace("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn wrong_grant_subject_refuses_in_fresh_history_before_pending_and_transport() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let mut wrong = initial();
    wrong.authority_grant.subject = "order:O2".to_owned();
    let refusal = match store
        .authorize_pending(&wrong)
        .expect("native policy result")
    {
        Err(refusal) => refusal,
        Ok(_) => panic!("wrong subject authorized"),
    };
    assert_eq!(refusal.reason, I11RefusalReason::AuthorityMismatch);
    assert_eq!(refusal.attempt.authority_grant.subject, "order:O2");
    assert_eq!(refusal.attempt.decision.subject, "order:O1");
    assert_eq!(refusal.history.usage.history_events, 0);
    assert_eq!(refusal.history.usage.transport_calls, 0);
    assert!(refusal.history.documents.is_empty());
    assert!(std::fs::read_dir(root.path())
        .expect("actual output")
        .next()
        .is_none());
}

#[test]
#[trace("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn receipt_request_and_adapter_mismatches_refuse_before_transport() {
    for receipt in [
        TransportReceipt {
            request: "request:foreign".to_owned(),
            ..initial().transport_receipt
        },
        TransportReceipt {
            adapter: "fixture/foreign-adapter/1".to_owned(),
            ..initial().transport_receipt
        },
    ] {
        let root = tempfile::tempdir().expect("owned output");
        let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
        let attempt = I11Attempt {
            transport_receipt: receipt,
            ..initial()
        };
        let refusal = match store
            .authorize_pending(&attempt)
            .expect("native policy result")
        {
            Err(refusal) => refusal,
            Ok(_) => panic!("foreign receipt authorized"),
        };
        assert_eq!(refusal.reason, I11RefusalReason::ReceiptMismatch);
        assert_eq!(refusal.history.usage.transport_calls, 0);
        assert!(refusal.history.documents.is_empty());
    }
}

#[test]
#[trace("FSpec-FR-182-AC-1")]
fn actual_transport_limit_fault_retains_durable_pending_and_zero_calls() {
    let root = tempfile::tempdir().expect("owned output");
    let configured = I11Limits {
        max_transport_calls: 0,
        ..limits()
    };
    let mut store = I11HistoryStore::create_in(root.path(), configured).expect("fresh store");
    let authorized = store
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorization");
    assert!(matches!(
        store.reconcile(authorized),
        Err(I11Fault::Limit(I11Limit::TransportCalls))
    ));
    let history = store
        .snapshot()
        .expect("actual partial history after operational fault");
    assert_eq!(history.configured_limits, configured);
    assert_eq!(history.effective_limits, configured.effective());
    assert_eq!(history.usage.history_events, 1);
    assert_eq!(history.usage.transport_calls, 0);
    assert_eq!(history.documents[0].event, initial_pending());
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn reopen_bounds_directory_entries_before_reading_untrusted_event_bytes() {
    let root = tempfile::tempdir().expect("owned output");
    std::fs::write(root.path().join("000000.json"), b"invalid").expect("first file");
    std::fs::write(root.path().join("000001.json"), b"invalid").expect("second file");
    assert!(matches!(
        I11HistoryStore::open_existing(
            root.path(),
            I11Limits {
                max_history_events: 1,
                ..limits()
            }
        ),
        Err(I11Fault::Limit(I11Limit::HistoryEvents))
    ));
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn torn_temporary_event_file_is_removed_on_reopen_and_never_counts_as_history() {
    let root = tempfile::tempdir().expect("owned output");
    {
        let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
        let authorized = store
            .authorize_pending(&initial())
            .expect("storage")
            .expect("authorization");
        drop(authorized);
    }
    let stray = root.path().join(".000001.json.tmp");
    std::fs::write(&stray, br#"{"event":"retry","now"#).expect("torn write");
    let mut reopened = I11HistoryStore::open_existing(root.path(), limits())
        .expect("reopen ignores the unacknowledged torn file");
    assert!(!stray.exists());
    assert_eq!(
        reopened.snapshot().expect("snapshot").usage.history_events,
        1
    );
    let authorized = reopened
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorization");
    let result = reopened.reconcile(authorized).expect("real transport");
    assert_eq!(result.history.usage.transport_calls, 1);
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn reopen_recovers_a_published_pending_link_once_and_refuses_an_unrelated_copy() {
    let root = tempfile::tempdir().expect("owned output");
    let pending = {
        let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
        store
            .authorize_pending(&initial())
            .expect("storage")
            .expect("authorized");
        store.snapshot().expect("committed pending")
    };
    let event = root.path().join("000000.json");
    let temp = root.path().join(".000000.json.tmp");
    std::fs::hard_link(&event, &temp).expect("interruption just after publication");
    for _ in 0..2 {
        let store =
            I11HistoryStore::open_existing(root.path(), limits()).expect("reopen linked pending");
        assert_eq!(store.snapshot().expect("exactly one pending"), pending);
        assert!(!temp.exists());
    }
    std::fs::copy(&event, &temp).expect("identical bytes under an unrelated file identity");
    assert!(matches!(
        I11HistoryStore::open_existing(root.path(), limits()),
        Err(I11Fault::InvalidHistory)
    ));
    assert_eq!(std::fs::read(&temp).unwrap(), pending.documents[0].bytes);
    assert_eq!(std::fs::read(&event).unwrap(), pending.documents[0].bytes);
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn reopen_checks_the_first_pending_before_reading_an_oversized_later_document() {
    let root = tempfile::tempdir().expect("owned output");
    I11HistoryStore::create_in(root.path(), limits())
        .expect("fresh store")
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorized");
    let first = root.path().join("000000.json");
    let size = std::fs::metadata(&first).unwrap().len();
    let bounded = I11Limits {
        max_history_bytes: size - 1,
        ..limits()
    };
    std::fs::write(
        root.path().join("000001.json"),
        vec![0; bounded.max_document_bytes as usize + 1],
    )
    .unwrap();
    assert!(matches!(
        I11HistoryStore::open_existing(root.path(), bounded),
        Err(I11Fault::Limit(I11Limit::HistoryBytes))
    ));
    assert!(matches!(
        I11HistoryStore::open_existing(root.path(), limits()),
        Err(I11Fault::Limit(I11Limit::DocumentBytes))
    ));
    std::fs::write(first, b"{}").unwrap();
    assert!(matches!(
        I11HistoryStore::open_existing(root.path(), limits()),
        Err(I11Fault::Decode(_))
    ));
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn stray_temporary_file_does_not_block_the_next_atomic_commit() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let authorized = store
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorization");
    drop(authorized);
    let stray = root.path().join(".000001.json.tmp");
    std::fs::write(&stray, b"partial").expect("torn write");
    let authorized = store
        .authorize_pending(&initial())
        .expect("storage")
        .expect("authorization");
    assert!(!stray.exists());
    let result = store.reconcile(authorized).expect("real transport");
    assert_eq!(result.history.usage.history_events, 4);
    let reopened = I11HistoryStore::open_existing(root.path(), limits()).expect("reopen");
    assert_eq!(reopened.snapshot().expect("snapshot"), result.history);
}

#[test]
#[trace("FSpec-FR-182-AC-4")]
fn genuinely_existing_event_file_is_never_replaced_and_leaves_no_temporary() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let existing = root.path().join("000000.json");
    std::fs::write(&existing, b"other").expect("existing event");
    match store.authorize_pending(&initial()) {
        Err(I11Fault::Io(error)) => assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists),
        _ => panic!("an existing event must report AlreadyExists"),
    }
    assert_eq!(std::fs::read(&existing).expect("unchanged"), b"other");
    assert!(!root.path().join(".000000.json.tmp").exists());
}

#[test]
#[trace("FSpec-FR-182-AC-3")]
fn unparseable_clock_input_is_an_input_fault_not_invalid_history() {
    let root = tempfile::tempdir().expect("owned output");
    let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
    let mut attempt = initial();
    attempt.now_ns = "not-a-number".to_owned();
    assert!(matches!(
        store.authorize_pending(&attempt),
        Err(I11Fault::InvalidInput)
    ));
    assert_eq!(store.snapshot().expect("snapshot").usage.history_events, 0);
}

fn caller() -> filament_integration::i11::IsolatedI11Facade {
    filament_integration::i11::IsolatedI11Facade::new(
        limits(),
        filament_observation::authority::Limits::owner_max(),
        filament_observation::authority::query::Limits::owner_max(),
    )
}

fn jcs(value: &impl serde::Serialize) -> Vec<u8> {
    let value = serde_json::to_value(value).expect("authored input");
    filament_canonical::to_vec(&value, filament_canonical::Limits::new(65_536))
        .expect("canonical input")
}

fn references(prefix: &str) -> serde_json::Value {
    serde_json::json!({
        "manifest": format!("{prefix}/manifest.txt"),
        "decision": format!("{prefix}/decision.json"),
        "authority_grant": format!("{prefix}/grant.json"),
        "idempotency_key": format!("{prefix}/key.json"),
        "effect_request": format!("{prefix}/request.json"),
        "transport_receipt": format!("{prefix}/receipt.json"),
        "now_ns": format!("{prefix}/now.txt")
    })
}

fn write_inputs(root: &std::path::Path, prefix: &str, attempt: &I11Attempt) {
    std::fs::write(
        root.join("original-constructor-facts.json"),
        include_bytes!("fixtures/i11/native-facade/inputs/original-constructor-facts.json"),
    )
    .expect("independent original constructor facts");
    let path = root.join(prefix);
    std::fs::create_dir(&path).expect("input fixture directory");
    for (name, bytes) in [
        ("manifest.txt", attempt.manifest.as_bytes().to_vec()),
        ("decision.json", jcs(&attempt.decision)),
        ("grant.json", jcs(&attempt.authority_grant)),
        ("request.json", jcs(&attempt.effect_request)),
        ("receipt.json", jcs(&attempt.transport_receipt)),
        ("key.json", attempt.idempotency_key.as_bytes().to_vec()),
        ("now.txt", attempt.now_ns.as_bytes().to_vec()),
    ] {
        std::fs::write(path.join(name), bytes).expect("authored immutable input");
    }
}

#[test]
#[trace(
    "FSpec-FR-182-AC-4",
    "FSpec-FR-182-AC-5",
    "FSpec-IT-078-SC-01",
    "FSpec-IT-078-SC-02"
)]
fn real_facade_drops_caller_reopens_owned_history_and_retains_same_native_evidence() {
    use filament_integration::i11::I11StepResult;
    use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
    let inputs = tempfile::tempdir().expect("immutable provision root");
    let output = tempfile::tempdir().expect("separate owned output root");
    write_inputs(inputs.path(), "first", &initial());
    write_inputs(
        inputs.path(),
        "resumed",
        &I11Attempt {
            now_ns: "2".to_owned(),
            ..initial()
        },
    );
    std::fs::write(
        inputs.path().join("producer.json"),
        include_bytes!("fixtures/i11/native-facade/inputs/producer.json"),
    )
    .expect("independent raw proposal");
    let original = jcs(
        &serde_json::json!({"producer":"producer.json", "original_constructor_facts":"original-constructor-facts.json", "steps":[
            {"operation":"persist_pending_and_drop", "inputs": references("first")},
            {"operation":"reopen_and_reconcile", "inputs": references("resumed")}
        ]}),
    );
    let caller = caller();
    let cancel = fsl_replay::Cancel::new();
    let prepared = caller
        .prepare(&original, &cancel)
        .expect("native pure preparation");
    assert_eq!(caller.references(&prepared).len(), 16);
    let response = caller
        .invoke(&prepared, inputs.path(), output.path(), &cancel)
        .expect("actual native execution");
    let observation = caller
        .observation(&response)
        .expect("complete native observation");
    let success = match &response {
        Ok(success) => success,
        Err(_) => panic!("restart policy refused"),
    };
    assert!(std::ptr::eq(success.evidence(), observation.evidence()));
    assert_eq!(success.steps().len(), 2);
    let I11StepResult::PendingDropped(pending) = &success.steps()[0] else {
        panic!("no real durable drop boundary");
    };
    assert_eq!(pending.usage.history_events, 1);
    assert_eq!(pending.usage.transport_calls, 0);
    let I11StepResult::Reconciled(resumed) = &success.steps()[1] else {
        panic!("no actual resumed execution");
    };
    assert_eq!(resumed.history.usage.transport_calls, 1);
    assert_eq!(resumed.history.documents[0], pending.documents[0]);
    assert_eq!(resumed.receipt.lineage.retries, vec!["2"]);
    let wire = serde_json::to_value(&observation)
        .expect("full owner observation, with original result still alive");
    assert_eq!(
        wire["original_descriptor"],
        serde_json::to_value(original).expect("original bytes")
    );
    assert_eq!(
        wire["steps"][0]["pending_dropped"]["usage"]["transport_calls"],
        0
    );
    assert_eq!(
        wire["steps"][1]["reconciled"]["receipt"]["transport_receipt"]["identity"],
        "receipt:T1"
    );
    assert_eq!(
        wire["business_evidence"]["documents"]
            .as_array()
            .expect("complete owner documents")
            .len(),
        11
    );
}

#[test]
#[trace("FSL-FR-1061-AC-6")]
fn preparation_enumerates_missing_inputs_without_io_and_rejects_duplicate_unknown_or_escaping_descriptor_fields(
) {
    use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
    let caller = caller();
    let cancel = fsl_replay::Cancel::new();
    let descriptor = serde_json::json!({"producer":"not-created/producer.json", "original_constructor_facts":"original-constructor-facts.json", "steps":[
        {"operation":"authorize_reconcile", "inputs":references("not-created")}
    ]});
    let prepared = caller
        .prepare(&jcs(&descriptor), &cancel)
        .expect("preparation does not read missing files");
    assert_eq!(caller.references(&prepared).len(), 9);
    assert!(caller
        .references(&prepared)
        .iter()
        .any(|reference| reference == "not-created/producer.json"));
    let mut escaping = descriptor.clone();
    escaping["producer"] = serde_json::json!("../outside.json");
    assert!(caller.prepare(&jcs(&escaping), &cancel).is_err());
    let mut unknown = descriptor;
    unknown["hidden_read"] = serde_json::json!("outside.json");
    assert!(caller.prepare(&jcs(&unknown), &cancel).is_err());
    let duplicate = br#"{"producer":"a","producer":"b","steps":[]}"#;
    let error = match caller.prepare(duplicate, &cancel) {
        Err(error) => error,
        Ok(_) => panic!("duplicate field admitted"),
    };
    assert!(matches!(
        error,
        filament_integration::i11::I11InputError::Decode(I11Fault::Read(_))
    ));
}

#[test]
#[trace("FSpec-FR-182-AC-1", "FSpec-FR-182-AC-5")]
fn facade_operational_fault_retains_native_business_context_pending_bytes_and_actual_usage() {
    use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
    let inputs = tempfile::tempdir().expect("immutable inputs");
    let output = tempfile::tempdir().expect("owned output");
    write_inputs(inputs.path(), "initial", &initial());
    std::fs::write(
        inputs.path().join("producer.json"),
        include_bytes!("fixtures/i11/native-facade/inputs/producer.json"),
    )
    .expect("raw producer");
    let caller = filament_integration::i11::IsolatedI11Facade::new(
        I11Limits {
            max_transport_calls: 0,
            ..limits()
        },
        filament_observation::authority::Limits::owner_max(),
        filament_observation::authority::query::Limits::owner_max(),
    );
    let original = jcs(
        &serde_json::json!({"producer":"producer.json", "original_constructor_facts":"original-constructor-facts.json", "steps":[
            {"operation":"authorize_reconcile", "inputs":references("initial")}
        ]}),
    );
    let cancel = fsl_replay::Cancel::new();
    let prepared = caller
        .prepare(&original, &cancel)
        .expect("native original preparation");
    let fault = match caller.invoke(&prepared, inputs.path(), output.path(), &cancel) {
        Err(I11Fault::Execution(fault)) => fault,
        _ => panic!("transport limit did not remain a native operational fault"),
    };
    assert!(matches!(
        fault.cause(),
        I11Fault::Limit(I11Limit::TransportCalls)
    ));
    assert_eq!(fault.original(), original);
    assert_eq!(fault.evidence().qualified.records().len(), 1);
    assert_eq!(fault.evidence().documents.len(), 11);
    let history = fault
        .history()
        .expect("actual state acquired")
        .expect("actual failure snapshot");
    assert_eq!(history.usage.history_events, 1);
    assert_eq!(history.usage.transport_calls, 0);
    assert_eq!(history.documents[0].event, initial_pending());
}

#[test]
#[trace(
    "FSpec-FR-182-AC-1",
    "FSpec-FR-182-AC-2",
    "FSpec-FR-182-AC-3",
    "FSpec-IT-078-SC-01"
)]
fn real_facade_preserves_native_retry_changed_amount_and_fresh_subject_refusal_routes() {
    use filament_integration::i11::I11StepResult;
    use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
    for case in 0..3 {
        let inputs = tempfile::tempdir().expect("immutable inputs");
        let output = tempfile::tempdir().expect("fresh per-vector owned history");
        let first = initial();
        let mut second = I11Attempt {
            now_ns: "2".to_owned(),
            ..initial()
        };
        let expected_refusal = match case {
            0 => None,
            1 => {
                second.effect_request.arguments.amount.value = "1201".to_owned();
                Some(I11RefusalReason::ApprovedRequestMismatch)
            }
            2 => {
                second = initial();
                second.authority_grant.subject = "order:O2".to_owned();
                Some(I11RefusalReason::AuthorityMismatch)
            }
            _ => unreachable!("closed test cases"),
        };
        write_inputs(inputs.path(), "first", &first);
        write_inputs(inputs.path(), "second", &second);
        std::fs::write(
            inputs.path().join("producer.json"),
            include_bytes!("fixtures/i11/native-facade/inputs/producer.json"),
        )
        .expect("independent raw producer");
        let mut steps = Vec::new();
        if case != 2 {
            steps.push(serde_json::json!({"operation":"authorize_reconcile", "inputs":references("first")}));
        }
        steps.push(
            serde_json::json!({"operation":"authorize_reconcile", "inputs":references("second")}),
        );
        let original = jcs(
            &serde_json::json!({"producer":"producer.json", "original_constructor_facts":"original-constructor-facts.json", "steps":steps}),
        );
        let caller = caller();
        let cancel = fsl_replay::Cancel::new();
        let prepared = caller
            .prepare(&original, &cancel)
            .expect("real preparation");
        let result = caller
            .invoke(&prepared, inputs.path(), output.path(), &cancel)
            .expect("native invocation");
        match (expected_refusal, &result) {
            (None, Ok(success)) => {
                assert_eq!(success.steps().len(), 2);
                let I11StepResult::Reconciled(retry) = &success.steps()[1] else {
                    panic!("retry did not reconcile");
                };
                assert_eq!(retry.history.usage.transport_calls, 1);
                assert_eq!(retry.receipt.lineage.retries, vec!["2"]);
                assert_eq!(retry.receipt.effect_request.identity, "request:Q1");
                assert_eq!(retry.receipt.transport_receipt.identity, "receipt:T1");
            }
            (Some(reason), Err(refusal)) => {
                let I11StepResult::Refused(actual) =
                    refusal.steps().last().expect("actual policy result")
                else {
                    panic!("native refusal absent");
                };
                assert_eq!(actual.reason, reason);
                if case == 1 {
                    assert_eq!(actual.history.usage.transport_calls, 1);
                    assert_eq!(actual.history.usage.history_events, 3);
                    let I11StepResult::Reconciled(initial) = &refusal.steps()[0] else {
                        panic!("initial setup missing");
                    };
                    assert_eq!(actual.history, initial.history);
                    assert_eq!(
                        initial.receipt_bytes,
                        include_bytes!("fixtures/i11/initial-receipt.expected.json")
                    );
                } else {
                    assert_eq!(actual.history.usage.transport_calls, 0);
                    assert_eq!(actual.history.usage.history_events, 0);
                    assert!(actual.history.documents.is_empty());
                }
            }
            _ => panic!("native policy result changed"),
        }
        let observation = caller
            .observation(&result)
            .expect("whole original native result observation");
        assert_eq!(observation.evidence().qualified.records().len(), 1);
    }
}

#[test]
#[trace("FSL-FR-1061-AC-6")]
fn actual_native_receipt_ingress_rejects_malformed_duplicate_unknown_and_noncanonical_bytes_without_pending(
) {
    use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
    for control in 0..4 {
        let inputs = tempfile::tempdir().expect("immutable inputs");
        let output = tempfile::tempdir().expect("fresh owned output");
        write_inputs(inputs.path(), "initial", &initial());
        std::fs::write(
            inputs.path().join("producer.json"),
            include_bytes!("fixtures/i11/native-facade/inputs/producer.json"),
        )
        .expect("listed raw producer");
        let receipt = match control {
            0 => b"{".to_vec(),
            1 => br#"{"adapter":"fixture/refund-adapter/1","adapter":"fixture/refund-adapter/1"}"#
                .to_vec(),
            2 => {
                let mut wire =
                    serde_json::to_value(initial().transport_receipt).expect("authored receipt");
                wire["unknown"] = serde_json::json!(true);
                jcs(&wire)
            }
            3 => {
                let mut bytes = jcs(&initial().transport_receipt);
                bytes.push(b'\n');
                bytes
            }
            _ => unreachable!("closed controls"),
        };
        std::fs::write(inputs.path().join("initial/receipt.json"), receipt)
            .expect("selected ingress control");
        let descriptor = jcs(
            &serde_json::json!({"producer":"producer.json", "original_constructor_facts":"original-constructor-facts.json", "steps":[
                {"operation":"authorize_reconcile", "inputs":references("initial")}
            ]}),
        );
        let caller = caller();
        let cancel = fsl_replay::Cancel::new();
        let prepared = caller
            .prepare(&descriptor, &cancel)
            .expect("real preparation");
        let fault = match caller.invoke(&prepared, inputs.path(), output.path(), &cancel) {
            Err(fault) => fault,
            _ => panic!("invalid native receipt reached semantic execution"),
        };
        match control {
            0 | 1 => assert!(matches!(fault, I11Fault::Read(_))),
            2 => assert!(matches!(fault, I11Fault::Decode(_))),
            3 => assert!(matches!(fault, I11Fault::Noncanonical)),
            _ => unreachable!("closed controls"),
        }
        assert!(std::fs::read_dir(output.path())
            .expect("actual owned output")
            .next()
            .is_none());
    }
}

#[cfg(unix)]
#[test]
#[trace("FSL-FR-1061-AC-6")]
fn actual_native_input_reader_rejects_symlink_producer_without_effects() {
    use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
    let inputs = tempfile::tempdir().expect("admitted input root");
    let outside = tempfile::tempdir().expect("unlisted external input");
    let output = tempfile::tempdir().expect("owned output");
    std::fs::write(
        outside.path().join("producer.json"),
        include_bytes!("fixtures/i11/native-facade/inputs/producer.json"),
    )
    .expect("unlisted raw producer");
    std::os::unix::fs::symlink(
        outside.path().join("producer.json"),
        inputs.path().join("producer.json"),
    )
    .expect("symlink control");
    let descriptor = jcs(
        &serde_json::json!({"producer":"producer.json", "original_constructor_facts":"original-constructor-facts.json", "steps":[
            {"operation":"authorize_reconcile", "inputs":references("not-created")}
        ]}),
    );
    let caller = caller();
    let cancel = fsl_replay::Cancel::new();
    let prepared = caller
        .prepare(&descriptor, &cancel)
        .expect("pure reference enumeration");
    assert!(matches!(
        caller.invoke(&prepared, inputs.path(), output.path(), &cancel),
        Err(I11Fault::InputReference)
    ));
    assert!(std::fs::read_dir(output.path())
        .expect("actual owned output")
        .next()
        .is_none());
}
