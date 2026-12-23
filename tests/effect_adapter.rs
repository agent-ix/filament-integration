// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FSpec FR-182, FR-329 and FR-835: the general effect adapter over a real
//! history directory and an isolated local transport that meets the FR-835
//! transport obligation.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use filament_integration::effect::{
    AckRefusal, Approval, AuthorityGrant, Authorization, AuthorizationRefusal, DeliveryOutcome,
    EffectAdapter, EffectAdapterManifest, EffectEvent, EffectFault, EffectRequest, EffectTransport,
    Instant, ManifestInvalid, Receipt, TransportAck, TransportAnswer, TransportFault,
};
use filament_integration::i11::{I11Limit, I11Limits};
use ix_trace_rs::trace;
use serde_json::{json, Value};

mod support;

const ADAPTER: &str = "fixture/counter-adapter/1";
const OPERATION: &str = r#"{"node":"ix://test/counter/Counter/inc","package":"test/counter"}"#;

fn limits() -> I11Limits {
    I11Limits {
        max_document_bytes: 131_072,
        max_history_bytes: 1_048_576,
        max_history_events: 64,
        max_transport_calls: 8,
    }
}

fn canonical(value: &Value) -> Vec<u8> {
    filament_canonical::to_vec(value, filament_canonical::Limits::new(1_048_576))
        .expect("canonical test document")
}

fn manifest_value() -> Value {
    json!({
        "contract_version": "filament.effect-adapter/v1",
        "adapter": ADAPTER,
        "operations": [{
            "operation": OPERATION,
            "effect": "counter.increment",
            "scope": "counters/counter",
            "rights": ["increment"],
            "approvers": ["policy/auto-increment", "human/operator"],
            "observer": "counter-observer"
        }]
    })
}

fn manifest() -> EffectAdapterManifest {
    EffectAdapterManifest::admit(&canonical(&manifest_value()), 131_072).expect("valid manifest")
}

/// A record shaped as FSL's FR-822 recommendation record for the example.
fn recommendation() -> Value {
    static RECORD: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    RECORD
        .get_or_init(|| fsl::recommendation(&fsl::Case::example().analyze()))
        .clone()
}

fn approval_for(record: Value, result: &str) -> Approval {
    serde_json::from_value(json!({
        "actor": "policy/auto-increment",
        "decided": "1",
        "recommendation": record,
        "occurrence": {
            "result": {"authority": "fsl-analyze", "identity": result},
            "instance": {"authority": "workflow-host", "kind": "workflow-instance", "identity": [1, 2]}
        }
    }))
    .expect("typed approval")
}

fn approval() -> Approval {
    approval_for(recommendation(), "result:R1")
}

fn grant_for(subject: Value) -> AuthorityGrant {
    serde_json::from_value(json!({
        "actor": "policy/auto-increment",
        "action": "counter.increment",
        "subject": subject,
        "scope": "counters/counter",
        "rights": ["increment"],
        "issued": "1",
        "expiry": "100"
    }))
    .expect("typed grant")
}

fn grant() -> AuthorityGrant {
    grant_for(recommendation()["receiver"].clone())
}

fn fresh(root: &std::path::Path) -> EffectAdapter {
    EffectAdapter::create_in(root, manifest(), limits()).expect("fresh adapter")
}

fn reopen_with(
    root: &std::path::Path,
    manifest: EffectAdapterManifest,
    limits: I11Limits,
) -> Result<EffectAdapter, EffectFault> {
    let owner = support::request_owner::RequestOwner::new();
    EffectAdapter::open_existing(root, manifest, limits, &owner.bounds, &owner.workspace)
}

fn reopen(root: &std::path::Path) -> EffectAdapter {
    reopen_with(root, manifest(), limits()).expect("reopen")
}

fn observe(
    adapter: &mut EffectAdapter,
    key: &str,
    evidence: &filament_integration::effect::observation::ObservationEvidence,
    owner: &support::request_owner::RequestOwner,
) -> Result<filament_integration::effect::observation::ObservationOutcome, EffectFault> {
    adapter.observe(key, evidence, &owner.bounds, &owner.workspace)
}

fn admitted_assessed_root(
    receiver: &Value,
    observation: &filament_integration::effect::DocumentReference,
) -> Result<Value, filament_integration::effect::observation::UnreadableReceiver> {
    let owner = support::request_owner::RequestOwner::new();
    filament_integration::effect::observation::assessed_root(
        receiver,
        observation,
        &owner.bounds,
        &owner.workspace,
    )
}

fn admitted(authorization: Authorization) -> (String, bool) {
    match authorization {
        Authorization::Admitted { key, retry } => (key, retry),
        Authorization::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

fn refused(authorization: Authorization) -> AuthorizationRefusal {
    match authorization {
        Authorization::Refused(refusal) => refusal,
        Authorization::Admitted { key, .. } => panic!("admitted {key}"),
    }
}

fn delivered(outcome: DeliveryOutcome) -> Receipt {
    match outcome {
        DeliveryOutcome::Delivered(receipt) => *receipt,
        other => panic!("not delivered: {other:?}"),
    }
}

fn history_bytes(adapter: &EffectAdapter) -> Vec<Vec<u8>> {
    adapter
        .history()
        .iter()
        .map(|event| event.bytes.clone())
        .collect()
}

/// The isolated local transport. It deduplicates atomically by request
/// identity and canonical request: it compares content first, answers an
/// identical undecided repeat `in-flight`, refuses different content under a
/// held identity, and answers every decided repeat with the original
/// acknowledgement. While `gated`, an application waits for [`release`].
#[derive(Clone)]
struct LocalTransport(Rc<RefCell<TransportState>>);

struct TransportState {
    held: BTreeMap<String, Held>,
    gated: bool,
    reject: bool,
    ack_time: u64,
    calls: u64,
    applied: u64,
}

struct Held {
    content: Vec<u8>,
    decided: Option<TransportAck>,
}

impl LocalTransport {
    fn new(ack_time: u64) -> Self {
        Self(Rc::new(RefCell::new(TransportState {
            held: BTreeMap::new(),
            gated: false,
            reject: false,
            ack_time,
            calls: 0,
            applied: 0,
        })))
    }

    fn gated(self) -> Self {
        self.0.borrow_mut().gated = true;
        self
    }

    fn rejecting(self) -> Self {
        self.0.borrow_mut().reject = true;
        self
    }

    /// Complete every delayed application.
    fn release(&self) {
        let mut state = self.0.borrow_mut();
        state.gated = false;
        let pending: Vec<String> = state
            .held
            .iter()
            .filter(|(_, held)| held.decided.is_none())
            .map(|(identity, _)| identity.clone())
            .collect();
        for identity in pending {
            let ack = state.decide(&identity);
            if let Some(held) = state.held.get_mut(&identity) {
                held.decided = Some(ack);
            }
        }
    }

    fn calls(&self) -> u64 {
        self.0.borrow().calls
    }

    fn applied(&self) -> u64 {
        self.0.borrow().applied
    }
}

impl TransportState {
    fn decide(&mut self, identity: &str) -> TransportAck {
        let kind = if self.reject { "rejected" } else { "accepted" };
        if !self.reject {
            self.applied += 1;
        }
        TransportAck {
            adapter: ADAPTER.to_owned(),
            request: identity.to_owned(),
            identity: format!("ack:{}", self.held.len()),
            kind: kind.to_owned(),
            time: Instant(self.ack_time),
        }
    }
}

impl EffectTransport for LocalTransport {
    fn send(&mut self, request: &EffectRequest) -> Result<TransportAnswer, TransportFault> {
        let mut state = self.0.borrow_mut();
        state.calls += 1;
        let content = canonical(&serde_json::to_value(request).expect("request value"));
        if let Some(held) = state.held.get(&request.identity) {
            if held.content != content {
                return Ok(TransportAnswer::ContentConflict);
            }
            return Ok(match &held.decided {
                Some(ack) => TransportAnswer::Acknowledged(ack.clone()),
                None => TransportAnswer::InFlight,
            });
        }
        state.held.insert(
            request.identity.clone(),
            Held {
                content,
                decided: None,
            },
        );
        if state.gated {
            return Ok(TransportAnswer::InFlight);
        }
        let ack = state.decide(&request.identity);
        if let Some(held) = state.held.get_mut(&request.identity) {
            held.decided = Some(ack.clone());
        }
        Ok(TransportAnswer::Acknowledged(ack))
    }
}

#[test]
#[trace("FSpec-FR-835-AC-1")]
fn manifest_rejections_refuse_before_any_write() {
    let root = tempfile::tempdir().expect("owned output");
    let admit = |value: &Value| EffectAdapterManifest::admit(&canonical(value), 131_072);
    assert!(admit(&manifest_value()).is_ok());

    let mut unknown = manifest_value();
    unknown["transport"] = json!("tcp");
    let mut unknown_entry = manifest_value();
    unknown_entry["operations"][0]["pattern"] = json!("*");
    let mut missing = manifest_value();
    missing["operations"][0]
        .as_object_mut()
        .expect("entry")
        .remove("observer");
    let mut version = manifest_value();
    version["contract_version"] = json!("filament.effect-adapter/v2");
    let mut no_operations = manifest_value();
    no_operations["operations"] = json!([]);
    let mut no_rights = manifest_value();
    no_rights["operations"][0]["rights"] = json!([]);
    let mut no_approvers = manifest_value();
    no_approvers["operations"][0]["approvers"] = json!([]);
    let mut repeated_right = manifest_value();
    repeated_right["operations"][0]["rights"] = json!(["increment", "increment"]);
    let mut repeated_approver = manifest_value();
    repeated_approver["operations"][0]["approvers"] = json!(["human/operator", "human/operator"]);
    let mut duplicate = manifest_value();
    let top_array = json!([
        duplicate["contract_version"],
        ADAPTER,
        duplicate["operations"]
    ]);
    let mut entry_array = manifest_value();
    let entry = &duplicate["operations"][0];
    entry_array["operations"][0] = json!([
        entry["operation"],
        entry["effect"],
        entry["scope"],
        entry["rights"],
        entry["approvers"],
        entry["observer"]
    ]);
    let entry = duplicate["operations"][0].clone();
    duplicate["operations"]
        .as_array_mut()
        .expect("operations")
        .push(entry);
    for (value, expected) in [
        (top_array, ManifestInvalid::Members),
        (entry_array, ManifestInvalid::Members),
        (unknown, ManifestInvalid::Members),
        (unknown_entry, ManifestInvalid::Members),
        (missing, ManifestInvalid::Members),
        (version, ManifestInvalid::Version),
        (no_operations, ManifestInvalid::Empty),
        (no_rights, ManifestInvalid::Empty),
        (no_approvers, ManifestInvalid::Empty),
        (repeated_right, ManifestInvalid::RepeatedText),
        (repeated_approver, ManifestInvalid::RepeatedText),
        (duplicate, ManifestInvalid::DuplicateOperation),
    ] {
        assert_eq!(admit(&value), Err(expected), "{value}");
        for create in [true, false] {
            let result = admit(&value).map(|manifest| {
                if create {
                    EffectAdapter::create_in(root.path(), manifest, limits())
                } else {
                    reopen_with(root.path(), manifest, limits())
                }
            });
            assert_eq!(result.err(), Some(expected));
        }
    }
    let spaced = serde_json::to_vec_pretty(&manifest_value()).expect("pretty bytes");
    assert_eq!(
        EffectAdapterManifest::admit(&spaced, 131_072),
        Err(ManifestInvalid::NotCanonical)
    );
    assert_eq!(std::fs::read_dir(root.path()).expect("dir").count(), 0);
}

#[test]
#[trace("FSpec-FR-835-AC-2", "FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn manifest_bounds_refuse_with_zero_writes_and_calls() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let mut transport = LocalTransport::new(5);

    let mut other_operation = recommendation();
    other_operation["operation"] =
        json!(r#"{"node":"ix://test/counter/Counter/dec","package":"test/counter"}"#);
    let unlisted = approval_for(other_operation.clone(), "result:R1");
    assert_eq!(
        refused(
            adapter
                .authorize(&other_operation, &unlisted, &grant(), Instant(3))
                .expect("storage")
        ),
        AuthorizationRefusal::OperationNotInManifest
    );

    let mut scope = grant();
    scope.scope = "counters/other".to_owned();
    assert_eq!(
        refused(
            adapter
                .authorize(&recommendation(), &approval(), &scope, Instant(3))
                .expect("storage")
        ),
        AuthorizationRefusal::ScopeMismatch
    );
    let mut rights = grant();
    rights.rights = vec!["read".to_owned()];
    assert_eq!(
        refused(
            adapter
                .authorize(&recommendation(), &approval(), &rights, Instant(3))
                .expect("storage")
        ),
        AuthorizationRefusal::RightsMissing
    );
    assert!(adapter.history().is_empty());
    assert_eq!(transport.calls(), 0);

    let mut extra = grant();
    extra.rights = vec!["audit".to_owned(), "increment".to_owned()];
    let (key, retry) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &extra, Instant(3))
            .expect("storage"),
    );
    assert!(!retry);
    delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(5))
            .expect("dispatch"),
    );
}

#[test]
#[trace(
    "FSpec-FR-182-AC-8",
    "FSpec-FR-182-AC-3",
    "FSpec-FR-835-AC-2",
    "FSpec-FR-329-AC-3"
)]
fn substituted_arguments_and_unapproved_actor_refuse_with_zero_writes_and_calls() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let transport = LocalTransport::new(5);

    let mut substituted = recommendation();
    substituted["arguments"] = json!([{"integer": "5"}]);
    assert_eq!(
        refused(
            adapter
                .authorize(&substituted, &approval(), &grant(), Instant(3))
                .expect("storage")
        ),
        AuthorizationRefusal::ApprovalMismatch
    );
    let mut receiver = recommendation();
    receiver["receiver"] = json!({"identity": "6f74686572"});
    assert_eq!(
        refused(
            adapter
                .authorize(&receiver, &approval(), &grant(), Instant(3))
                .expect("storage")
        ),
        AuthorizationRefusal::ApprovalMismatch
    );
    let mut stranger = approval();
    stranger.actor = "human/stranger".to_owned();
    let mut stranger_grant = grant();
    stranger_grant.actor = "human/stranger".to_owned();
    assert_eq!(
        refused(
            adapter
                .authorize(&recommendation(), &stranger, &stranger_grant, Instant(3))
                .expect("storage")
        ),
        AuthorizationRefusal::UnapprovedActor
    );
    assert!(adapter.history().is_empty());
    assert_eq!(std::fs::read_dir(root.path()).expect("dir").count(), 0);
    assert_eq!(transport.calls(), 0);
}

#[test]
#[trace("FSpec-FR-182-AC-8", "FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn expired_or_mismatched_grant_refuses_before_pending() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let authorize =
        |adapter: &mut EffectAdapter, approval: &Approval, grant: &AuthorityGrant, now| {
            refused(
                adapter
                    .authorize(&recommendation(), approval, grant, Instant(now))
                    .expect("storage"),
            )
        };
    assert_eq!(
        authorize(&mut adapter, &approval(), &grant(), 0),
        AuthorizationRefusal::Expired,
        "now before the decision"
    );
    let mut actor = grant();
    actor.actor = "human/operator".to_owned();
    let mut action = grant();
    action.action = "counter.reset".to_owned();
    let subject = grant_for(json!({"identity": "6f74686572"}));
    for mismatched in [actor, action, subject] {
        assert_eq!(
            authorize(&mut adapter, &approval(), &mismatched, 3),
            AuthorizationRefusal::AuthorityMismatch
        );
    }
    let mut early = approval();
    early.decided = Instant(0);
    assert_eq!(
        authorize(&mut adapter, &early, &grant(), 3),
        AuthorizationRefusal::Expired
    );
    assert_eq!(
        authorize(&mut adapter, &approval(), &grant(), 100),
        AuthorizationRefusal::Expired
    );
    assert!(adapter.history().is_empty());
}

#[test]
#[trace("FSpec-FR-182-AC-2", "FSpec-FR-182-AC-9", "FSpec-FR-329-AC-2")]
fn redelivered_approval_after_reopen_is_a_retry() {
    let root = tempfile::tempdir().expect("owned output");
    let mut transport = LocalTransport::new(5);
    let (key, _) = admitted(
        fresh(root.path())
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    );
    let mut adapter = reopen(root.path());
    let (again, retry) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(4))
            .expect("storage"),
    );
    assert_eq!(again, key);
    assert!(retry);
    let receipt = delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(5))
            .expect("dispatch"),
    );
    assert_eq!(receipt.receipt.lineage.retries, vec![Instant(4)]);
    assert_eq!(receipt.receipt.effect_request.identity, key);
    assert_eq!(transport.calls(), 1);
    assert_eq!(transport.applied(), 1);
    let pending = adapter
        .history()
        .iter()
        .filter(|event| matches!(event.event, EffectEvent::Pending { .. }))
        .count();
    assert_eq!(pending, 1);
}

#[test]
#[trace("FSpec-FR-182-AC-9", "FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn changed_recommendation_for_the_same_occurrence_after_reopen_is_a_key_conflict() {
    let root = tempfile::tempdir().expect("owned output");
    let transport = LocalTransport::new(5);
    admitted(
        fresh(root.path())
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    );
    let mut adapter = reopen(root.path());
    let before = history_bytes(&adapter);

    let mut changed = recommendation();
    changed["instance"] = json!("1");
    let changed_approval = approval_for(changed.clone(), "result:R1");
    assert_eq!(
        refused(
            adapter
                .authorize(&changed, &changed_approval, &grant(), Instant(4))
                .expect("storage")
        ),
        AuthorizationRefusal::KeyConflict
    );
    let mut changed_grant = grant();
    changed_grant.rights = vec!["increment".to_owned(), "audit".to_owned()];
    assert_eq!(
        refused(
            adapter
                .authorize(&recommendation(), &approval(), &changed_grant, Instant(4))
                .expect("storage")
        ),
        AuthorizationRefusal::KeyConflict
    );
    assert_eq!(history_bytes(&adapter), before);
    assert_eq!(adapter.history().len(), 1);
    assert_eq!(transport.calls(), 0);
}

#[test]
#[trace("FSpec-FR-182-AC-9", "FSpec-FR-182-AC-8")]
fn expired_or_rights_missing_redelivery_refuses_before_retry_or_key_conflict() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let mut transport = LocalTransport::new(150);
    let (key, _) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    );
    let pending = history_bytes(&adapter);
    let mut missing = grant();
    missing.rights = vec!["audit".to_owned()];
    assert_eq!(
        refused(
            adapter
                .authorize(&recommendation(), &approval(), &missing, Instant(4))
                .expect("storage")
        ),
        AuthorizationRefusal::RightsMissing
    );
    assert_eq!(history_bytes(&adapter), pending);
    assert_eq!(
        refused(
            adapter
                .authorize(&recommendation(), &approval(), &grant(), Instant(100))
                .expect("storage")
        ),
        AuthorizationRefusal::Expired
    );
    assert_eq!(history_bytes(&adapter), pending);
    assert_eq!(adapter.history().len(), 1);
    assert_eq!(transport.calls(), 0);
    // Reconciling the already pending key after expiry resends by its identity.
    let receipt = delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(150))
            .expect("dispatch"),
    );
    assert_eq!(receipt.receipt.effect_request.identity, key);
}

#[test]
#[trace("FSpec-FR-182-AC-9", "FSpec-FR-329-AC-1")]
fn two_results_with_identical_advise_records_issue_two_requests() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let mut transport = LocalTransport::new(5);
    let first = approval_for(recommendation(), "result:R1");
    let second = approval_for(recommendation(), "result:R2");
    let (one, _) = admitted(
        adapter
            .authorize(&recommendation(), &first, &grant(), Instant(3))
            .expect("storage"),
    );
    let (two, retry) = admitted(
        adapter
            .authorize(&recommendation(), &second, &grant(), Instant(3))
            .expect("storage"),
    );
    assert!(!retry);
    assert_ne!(one, two);
    let one = delivered(
        adapter
            .dispatch(&one, &mut transport, Instant(5))
            .expect("first"),
    );
    let two = delivered(
        adapter
            .dispatch(&two, &mut transport, Instant(5))
            .expect("second"),
    );
    assert_ne!(
        one.receipt.effect_request.identity,
        two.receipt.effect_request.identity
    );
    assert_eq!(one.receipt.decision, two.receipt.decision);
    assert_eq!(transport.applied(), 2);
}

#[test]
#[trace("FSpec-FR-182-AC-4", "FSpec-FR-182-AC-10", "FSpec-FR-835-AC-4")]
fn delayed_first_application_across_reopen_applies_once() {
    let root = tempfile::tempdir().expect("owned output");
    let mut transport = LocalTransport::new(6).gated();
    let key = {
        let mut adapter = fresh(root.path());
        let (key, _) = admitted(
            adapter
                .authorize(&recommendation(), &approval(), &grant(), Instant(3))
                .expect("storage"),
        );
        assert_eq!(
            adapter
                .dispatch(&key, &mut transport, Instant(5))
                .expect("first send"),
            DeliveryOutcome::UncertainDelivery
        );
        key
    };
    let mut adapter = reopen(root.path());
    assert_eq!(
        adapter
            .dispatch(&key, &mut transport, Instant(6))
            .expect("resend"),
        DeliveryOutcome::UncertainDelivery
    );
    assert_eq!(transport.applied(), 0);
    transport.release();
    assert_eq!(transport.applied(), 1);
    let receipt = delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(7))
            .expect("after release"),
    );
    assert_eq!(receipt.receipt.transport_receipt.request, key);
    assert_eq!(receipt.receipt.transport_receipt.time, Instant(6));
    assert_eq!(transport.calls(), 3);
    assert_eq!(transport.applied(), 1);
    // A delivered key is answered from the history with no further call.
    delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(8))
            .expect("recorded"),
    );
    assert_eq!(transport.calls(), 3);
}

#[test]
#[trace("FSpec-FR-835-AC-5", "FSpec-FR-835-AC-3", "FSpec-FR-182-AC-10")]
fn changed_content_under_one_request_identity_is_refused_by_the_transport() {
    let mut transport = LocalTransport::new(5).gated();
    let request = EffectRequest {
        adapter: ADAPTER.to_owned(),
        operation: "counter.increment".to_owned(),
        arguments: json!([]),
        identity: "request:Q1".to_owned(),
    };
    let mut changed = request.clone();
    changed.arguments = json!([{"integer": "5"}]);
    assert_eq!(transport.send(&request), Ok(TransportAnswer::InFlight));
    assert_eq!(
        transport.send(&changed),
        Ok(TransportAnswer::ContentConflict)
    );
    assert_eq!(transport.send(&request), Ok(TransportAnswer::InFlight));
    transport.release();
    let original = match transport.send(&request) {
        Ok(TransportAnswer::Acknowledged(ack)) => ack,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        transport.send(&changed),
        Ok(TransportAnswer::ContentConflict)
    );
    assert_eq!(
        transport.send(&request),
        Ok(TransportAnswer::Acknowledged(original))
    );
    assert_eq!(transport.applied(), 1);
}

#[test]
#[trace("FSpec-FR-182-AC-11", "FSpec-FR-835-AC-3", "FSpec-FR-835-AC-6")]
fn a_rejected_application_repeats_its_rejection_and_yields_no_receipt() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let mut transport = LocalTransport::new(5).rejecting();
    let (key, _) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    );
    let rejection = match adapter
        .dispatch(&key, &mut transport, Instant(5))
        .expect("dispatch")
    {
        DeliveryOutcome::DeliveryRejected(ack) => ack,
        other => panic!("{other:?}"),
    };
    assert_eq!(rejection.kind, "rejected");
    let request = match &adapter.history()[0].event {
        EffectEvent::Pending { request, .. } => request.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        transport.send(&request),
        Ok(TransportAnswer::Acknowledged(rejection.clone()))
    );
    assert_eq!(transport.applied(), 0);
    let reopened = reopen(root.path());
    assert_eq!(
        reopened.outcome(&key).expect("outcome"),
        DeliveryOutcome::DeliveryRejected(rejection)
    );
}

#[test]
#[trace("FSpec-FR-182-AC-10")]
fn transport_call_allowance_is_checked_before_sending() {
    let root = tempfile::tempdir().expect("owned output");
    let mut one_call = limits();
    one_call.max_transport_calls = 1;
    let mut adapter =
        EffectAdapter::create_in(root.path(), manifest(), one_call).expect("fresh adapter");
    let mut transport = LocalTransport::new(5).gated();
    let (key, _) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    );
    assert_eq!(
        adapter
            .dispatch(&key, &mut transport, Instant(5))
            .expect("first"),
        DeliveryOutcome::UncertainDelivery
    );
    let before = history_bytes(&adapter);
    assert!(matches!(
        adapter.dispatch(&key, &mut transport, Instant(6)),
        Err(EffectFault::Limit(I11Limit::TransportCalls))
    ));
    assert_eq!(history_bytes(&adapter), before);
    assert_eq!(transport.calls(), 1);
}

fn dispatched_uncertain(root: &std::path::Path) -> (String, LocalTransport) {
    let mut adapter = fresh(root);
    let mut transport = LocalTransport::new(5).gated();
    let (key, _) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(1))
            .expect("storage"),
    );
    assert_eq!(
        adapter
            .dispatch(&key, &mut transport, Instant(5))
            .expect("dispatch"),
        DeliveryOutcome::UncertainDelivery
    );
    (key, transport)
}

fn ack(key: &str, time: u64) -> TransportAck {
    TransportAck {
        adapter: ADAPTER.to_owned(),
        request: key.to_owned(),
        identity: "ack:external".to_owned(),
        kind: "accepted".to_owned(),
        time: Instant(time),
    }
}

#[test]
#[trace("FSpec-FR-182-AC-11")]
fn ack_dated_between_pending_and_dispatch_is_refused_on_reopen() {
    let root = tempfile::tempdir().expect("owned output");
    let (key, transport) = dispatched_uncertain(root.path());
    let mut adapter = reopen(root.path());
    let before = history_bytes(&adapter);
    assert_eq!(
        adapter
            .deliver_ack(&key, &ack(&key, 3), Instant(9))
            .expect("intake"),
        DeliveryOutcome::Refused(AckRefusal::StaleReceipt)
    );
    assert_eq!(
        adapter
            .deliver_ack(&key, &ack(&key, 10), Instant(9))
            .expect("intake"),
        DeliveryOutcome::Refused(AckRefusal::ReceiptMismatch)
    );
    assert_eq!(history_bytes(&adapter), before);
    assert_eq!(transport.calls(), 1);
    delivered(
        adapter
            .deliver_ack(&key, &ack(&key, 5), Instant(9))
            .expect("in window"),
    );
}

#[test]
#[trace("FSpec-FR-182-AC-14")]
fn ack_for_an_undispatched_key_is_refused_before_any_event() {
    let root = tempfile::tempdir().expect("owned output");
    let key = {
        let mut adapter = fresh(root.path());
        let (key, _) = admitted(
            adapter
                .authorize(&recommendation(), &approval(), &grant(), Instant(1))
                .expect("storage"),
        );
        assert_eq!(
            adapter
                .deliver_ack(&key, &ack(&key, 2), Instant(3))
                .expect("intake"),
            DeliveryOutcome::Refused(AckRefusal::NotDispatched)
        );
        key
    };
    let mut adapter = reopen(root.path());
    assert_eq!(
        adapter
            .deliver_ack(&key, &ack(&key, 2), Instant(3))
            .expect("redelivery"),
        DeliveryOutcome::Refused(AckRefusal::NotDispatched)
    );
    assert_eq!(adapter.history().len(), 1);
    assert_eq!(
        adapter.outcome(&key).expect("outcome"),
        DeliveryOutcome::UncertainDelivery
    );
    let mut transport = LocalTransport::new(4).gated();
    assert_eq!(
        adapter
            .dispatch(&key, &mut transport, Instant(4))
            .expect("dispatch"),
        DeliveryOutcome::UncertainDelivery
    );
    let before = history_bytes(&adapter);
    assert_eq!(
        adapter
            .deliver_ack(&key, &ack(&key, 2), Instant(5))
            .expect("replay"),
        DeliveryOutcome::Refused(AckRefusal::StaleReceipt),
        "the acknowledgement refused before dispatch stays stale"
    );
    assert_eq!(history_bytes(&adapter), before);
    delivered(
        adapter
            .deliver_ack(&key, &ack(&key, 4), Instant(5))
            .expect("after dispatch"),
    );
}

#[test]
#[trace("FSpec-FR-182-AC-11", "FSpec-FR-182-AC-3")]
fn stale_substituted_or_unknown_kind_ack_refuses_before_attribution() {
    let root = tempfile::tempdir().expect("owned output");
    let (key, _) = dispatched_uncertain(root.path());
    let mut adapter = reopen(root.path());
    let before = history_bytes(&adapter);
    let mut unknown = ack(&key, 6);
    unknown.kind = "delivered".to_owned();
    let mut empty = ack(&key, 6);
    empty.identity = String::new();
    let other_request = ack("request:other", 6);
    let mut other_adapter = ack(&key, 6);
    other_adapter.adapter = "fixture/other-adapter".to_owned();
    for (candidate, expected) in [
        (unknown, AckRefusal::UnknownKind),
        (empty, AckRefusal::EmptyIdentity),
        (other_request, AckRefusal::ReceiptMismatch),
        (other_adapter, AckRefusal::ReceiptMismatch),
        (ack(&key, 4), AckRefusal::StaleReceipt),
    ] {
        assert_eq!(
            adapter
                .deliver_ack(&key, &candidate, Instant(9))
                .expect("intake"),
            DeliveryOutcome::Refused(expected)
        );
    }
    assert_eq!(history_bytes(&adapter), before);
}

#[test]
#[trace("FSpec-FR-182-AC-11", "FSpec-FR-182-AC-2", "FSpec-FR-329-AC-2")]
fn genuine_redelivery_after_reopen_is_a_duplicate() {
    let root = tempfile::tempdir().expect("owned output");
    let mut transport = LocalTransport::new(5);
    let (key, original) = {
        let mut adapter = fresh(root.path());
        let (key, _) = admitted(
            adapter
                .authorize(&recommendation(), &approval(), &grant(), Instant(3))
                .expect("storage"),
        );
        let receipt = delivered(
            adapter
                .dispatch(&key, &mut transport, Instant(5))
                .expect("dispatch"),
        );
        (key, receipt.receipt.transport_receipt)
    };
    let mut adapter = reopen(root.path());
    let count = adapter.history().len();
    let receipt = delivered(
        adapter
            .deliver_ack(&key, &original, Instant(9))
            .expect("redelivery"),
    );
    assert_eq!(
        receipt.receipt.lineage.duplicates,
        vec![original.identity.clone()]
    );
    assert_eq!(adapter.history().len(), count + 1);
    assert!(matches!(
        adapter.history()[count].event,
        EffectEvent::Duplicate { .. }
    ));
    let mut conflicting = original.clone();
    conflicting.identity = "ack:forged".to_owned();
    let before = history_bytes(&adapter);
    assert_eq!(
        adapter
            .deliver_ack(&key, &conflicting, Instant(9))
            .expect("intake"),
        DeliveryOutcome::Refused(AckRefusal::AckConflict)
    );
    assert_eq!(history_bytes(&adapter), before);
    assert_eq!(transport.calls(), 1);
    let standing = delivered(adapter.outcome(&key).expect("outcome"));
    assert_eq!(standing.receipt.transport_receipt, original);
}

#[test]
#[trace("FSpec-FR-182-AC-11", "FSpec-FR-182-AC-9")]
fn reopen_validates_history_without_appending() {
    let root = tempfile::tempdir().expect("owned output");
    let mut transport = LocalTransport::new(5);
    let key = {
        let mut adapter = fresh(root.path());
        let (key, _) = admitted(
            adapter
                .authorize(&recommendation(), &approval(), &grant(), Instant(3))
                .expect("storage"),
        );
        admitted(
            adapter
                .authorize(&recommendation(), &approval(), &grant(), Instant(4))
                .expect("retry"),
        );
        let receipt = delivered(
            adapter
                .dispatch(&key, &mut transport, Instant(5))
                .expect("dispatch"),
        );
        delivered(
            adapter
                .deliver_ack(&key, &receipt.receipt.transport_receipt, Instant(6))
                .expect("duplicate"),
        );
        key
    };
    let first = reopen(root.path());
    let second = reopen(root.path());
    assert_eq!(history_bytes(&first), history_bytes(&second));
    assert_eq!(first.history().len(), 5);
    assert_eq!(
        std::fs::read_dir(root.path()).expect("dir").count(),
        first.history().len()
    );
    assert_eq!(
        first.outcome(&key).expect("outcome"),
        second.outcome(&key).expect("outcome")
    );

    // A stored acknowledgement that intake would refuse makes the history invalid.
    let path = root.path().join("000003.json");
    let mut tampered: Value =
        serde_json::from_slice(&std::fs::read(&path).expect("stored ack")).expect("event");
    tampered["ack"]["time"] = json!("4");
    std::fs::write(&path, canonical(&tampered)).expect("tamper");
    assert!(matches!(
        {
            let owner = support::request_owner::RequestOwner::new();
            EffectAdapter::open_existing(
                root.path(),
                manifest(),
                limits(),
                &owner.bounds,
                &owner.workspace,
            )
        },
        Err(EffectFault::InvalidHistory)
    ));
}

#[test]
#[trace("FSpec-FR-835-AC-6", "FSpec-FR-182-AC-1", "FSpec-FR-182-AC-5")]
fn an_accepted_receipt_uses_the_manifest_spelling_and_carries_no_observation() {
    let root = tempfile::tempdir().expect("owned output");
    let mut adapter = fresh(root.path());
    let mut transport = LocalTransport::new(5);
    let (key, _) = admitted(
        adapter
            .authorize(&recommendation(), &approval(), &grant(), Instant(3))
            .expect("storage"),
    );
    let receipt = delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(5))
            .expect("dispatch"),
    );
    let document: Value = serde_json::from_slice(&receipt.bytes).expect("receipt JSON");
    assert_eq!(receipt.bytes, canonical(&document));
    let members = |value: &Value| -> Vec<String> {
        value.as_object().expect("object").keys().cloned().collect()
    };
    assert_eq!(
        members(&document),
        [
            "authority_grant",
            "contract_version",
            "decision",
            "effect_request",
            "idempotency_key",
            "lineage",
            "transport_receipt"
        ]
    );
    assert_eq!(document["contract_version"], "filament.effect-decision/v1");
    assert_eq!(document["decision"], recommendation());
    assert_eq!(
        members(&document["authority_grant"]),
        ["action", "actor", "approval", "expiry", "issued", "rights", "scope", "subject"]
    );
    assert_eq!(
        members(&document["authority_grant"]["approval"]),
        ["actor", "decided", "occurrence"]
    );
    assert_eq!(
        members(&document["effect_request"]),
        ["adapter", "arguments", "identity", "operation"]
    );
    assert_eq!(
        members(&document["transport_receipt"]),
        ["adapter", "identity", "kind", "request", "time"]
    );
    assert_eq!(
        members(&document["lineage"]),
        ["duplicates", "refusals", "retries", "supersessions"]
    );
    let tuple = canonical(&json!([
        ADAPTER,
        approval().occurrence,
        "counter.increment"
    ]));
    assert_eq!(
        document["idempotency_key"].as_str().map(str::as_bytes),
        Some(&tuple[..])
    );
    assert_eq!(
        document["effect_request"]["identity"],
        document["idempotency_key"]
    );
    assert_eq!(
        document["transport_receipt"]["request"],
        document["idempotency_key"]
    );
    assert_eq!(document["effect_request"]["operation"], "counter.increment");
    assert_eq!(
        document["effect_request"]["arguments"],
        recommendation()["arguments"]
    );
    assert!(document.get("effect_observation").is_none());
}

/// FSL's public `native-analyze/1` entry over the documented
/// `examples/protocol-recommendation` workflow, read from the locked FSL
/// checkout into a private working directory.
mod fsl {

    use filament_exact::{Bounds, Stop, StorageBudget};
    use fsl_analyze::analyze::document::Negotiate;
    use fsl_analyze::analyze::{ClaimItem, DispositionDiagnostic};
    use fsl_replay::Cancel;
    use fsl_route::routing::RouteDisposition;
    use fsl_route::CandidateOutcome;
    use serde_json::{json, Value};

    use super::support::fsl_root;

    /// Selects the single registered candidate; anything else is unsupported.
    struct SingleCandidate;

    impl Negotiate for SingleCandidate {
        fn negotiate(
            &mut self,
            _item: &ClaimItem,
            candidates: &CandidateOutcome,
            _bounds: &Bounds,
            _storage: &StorageBudget,
            _cancel: &Cancel,
        ) -> Result<(RouteDisposition, Option<DispositionDiagnostic>), Stop> {
            Ok(match candidates {
                CandidateOutcome::Candidates(set) => match set.candidates() {
                    [candidate] => (RouteDisposition::Supported(candidate.clone()), None),
                    _ => (RouteDisposition::Unsupported, None),
                },
                CandidateOutcome::UnknownBackend(_) => (RouteDisposition::InvalidRequest, None),
            })
        }
    }

    pub struct Case {
        pub(super) directory: tempfile::TempDir,
        pub request: Value,
    }

    pub struct Outcome {
        pub exit: u8,
        pub document: Value,
    }

    impl Case {
        pub fn example() -> Self {
            let directory = tempfile::tempdir().expect("private working directory");
            let example = fsl_root().join("examples/protocol-recommendation");
            for file in [
                "workflow.native",
                "start.json",
                "source-pre.json",
                "source-post.json",
            ] {
                std::fs::copy(example.join(file), directory.path().join(file))
                    .expect("example input");
            }
            std::fs::copy(
                fsl_root().join("fsl-command/tests/fixtures/cli-contract/counter.semantic-ir.json"),
                directory.path().join("counter.json"),
            )
            .expect("counter model");
            let mut request: Value = serde_json::from_slice(
                &std::fs::read(example.join("analyze.json")).expect("example request"),
            )
            .expect("request JSON");
            request["request"]["models"][0]["source"]["file"] = json!("counter.json");
            Self { directory, request }
        }

        /// Write `document` and select it by its own identity.
        pub fn select_document(&mut self, file: &str, document: &Value) {
            std::fs::write(self.directory.path().join(file), document.to_string())
                .expect("document file");
            self.request["request"]["documents"]
                .as_array_mut()
                .expect("documents")
                .push(json!({"file": file}));
        }

        /// Select one effect-decision receipt for item 0.
        pub fn select_receipt(&mut self, identity: &str, bytes: &[u8]) {
            let file = format!("{identity}.json");
            std::fs::write(self.directory.path().join(&file), bytes).expect("receipt file");
            let reference = json!({"authority": "receipt-authority", "identity": identity});
            self.request["request"]["documents"]
                .as_array_mut()
                .expect("documents")
                .push(json!({"file": file, "identity": reference}));
            let item = &mut self.request["request"]["items"][0];
            if item.get("effect_decisions").is_none() {
                item["effect_decisions"] = json!([]);
            }
            item["effect_decisions"]
                .as_array_mut()
                .expect("effect decisions")
                .push(reference);
        }

        /// The caller checks the returned document against the same original
        /// native computation before handing its item to the adapter.
        pub fn assessed_item(&self) -> Value {
            use fsl_analyze::provider::ProviderOptions;
            use fsl_command::command::{
                with_analyze_execution, AnalyzeReadLimits, CommandLimits, RunLimits,
            };
            use fsl_foundation::{Setting, SettingLimits};

            let path = self.directory.path().join("analyze.json");
            std::fs::write(&path, self.request.to_string()).unwrap();
            let mut caller = CommandLimits::analyze();
            for setting in [Setting::I2NativeJoinStorage, Setting::I2ReadStorageBytes] {
                assert!(SettingLimits::set_bound(
                    &mut caller,
                    setting,
                    1_000_000_000
                ));
            }
            let mut negotiate = SingleCandidate;
            with_analyze_execution(
                &path,
                RunLimits::default(),
                &caller,
                &mut negotiate,
                Vec::new(),
                &ProviderOptions::default(),
                &Cancel::new(),
                |execution| {
                    let (reader, compute) = execution.into_parts();
                    let result = compute.execute().expect("original recording assessment");
                    let bytes = result.value.to_bytes().unwrap();
                    let limits = AnalyzeReadLimits {
                        bytes: 16_777_216,
                        items: 1,
                        replay_cases: 1000,
                    };
                    reader
                        .read_recording_result(&bytes, limits)
                        .expect("original caller admission");
                    result.value.as_value()["items"][0].clone()
                },
            )
            .expect("prepare the recording request")
        }

        pub fn analyze(&self) -> Outcome {
            let path = self.directory.path().join("analyze.json");
            std::fs::write(&path, self.request.to_string()).expect("request file");
            let mut negotiate = SingleCandidate;
            match fsl_command::command::analyze(&path, &mut negotiate, &Cancel::new()) {
                Ok(result) => Outcome {
                    exit: result.exit_code,
                    document: result.value.as_value().clone(),
                },
                Err(error) => {
                    let document = error.outcome_document();
                    let bytes = fsl_command::outcome_format::outcome_document_bytes(&document)
                        .expect("outcome bytes");
                    Outcome {
                        exit: error.category().exit_code(),
                        document: serde_json::from_slice(&bytes).expect("outcome JSON"),
                    }
                }
            }
        }
    }

    /// The FR-822 record of the first recommend step of item 0's counterexample.
    pub fn recommendation(outcome: &Outcome) -> Value {
        outcome.document["items"][0]["counterexample"]["prefix"]
            .as_array()
            .expect("counterexample prefix")
            .iter()
            .map(|step| &step["transition"]["recommendation"])
            .find(|record| record["type"] == "protocol-recommendation")
            .expect("a recommendation step")
            .clone()
    }
}

fn effect_decision_refusal(outcome: &fsl::Outcome) -> String {
    assert_eq!(outcome.exit, 20, "{}", outcome.document);
    let diagnostic = &outcome.document["diagnostics"][0];
    assert_eq!(diagnostic["code"], "invalid_runtime_input", "{diagnostic}");
    diagnostic["message"]
        .as_str()
        .expect("diagnostic message")
        .to_owned()
}

/// An adapter over the actual FSL recommendation record of the example.
fn adapter_receipt_for(record: &Value) -> Receipt {
    let root = tempfile::tempdir().expect("owned output");
    let mut value = manifest_value();
    value["operations"][0]["operation"] = record["operation"].clone();
    let manifest = EffectAdapterManifest::admit(&canonical(&value), 131_072).expect("manifest");
    let mut adapter = EffectAdapter::create_in(root.path(), manifest, limits()).expect("adapter");
    let approval = approval_for(record.clone(), "recommendation-outcome");
    let grant = grant_for(record["receiver"].clone());
    let (key, _) = admitted(
        adapter
            .authorize(record, &approval, &grant, Instant(3))
            .expect("storage"),
    );
    let mut transport = LocalTransport::new(5);
    delivered(
        adapter
            .dispatch(&key, &mut transport, Instant(5))
            .expect("dispatch"),
    )
}

#[test]
#[trace(
    "FSpec-FR-329-AC-1",
    "FSpec-FR-329-AC-4",
    "FSpec-FR-835-AC-6",
    "FSpec-FR-182-AC-1",
    "FSpec-IT-078-SC-01"
)]
fn an_adapter_receipt_for_the_emitted_recommendation_binds_in_fsl_analyze() {
    let mut case = fsl::Case::example();
    let baseline = case.analyze();
    assert_eq!(baseline.exit, 10, "{}", baseline.document);
    let record = fsl::recommendation(&baseline);
    let receipt = adapter_receipt_for(&record);
    assert_eq!(receipt.receipt.decision, record);
    case.select_receipt("adapter-receipt", &receipt.bytes);
    let bound = case.analyze();
    assert_eq!(bound.exit, 10, "{}", bound.document);
    assert_eq!(
        bound.document, baseline.document,
        "binding leaves the outcome unchanged"
    );
}

#[test]
#[trace("FSpec-FR-329-AC-4")]
fn an_i11_qualification_receipt_keeps_the_shared_v1_envelope() {
    use filament_integration::i11::{
        Arguments, AuthorityGrant as I11Grant, Decision, EffectDecisionReceipt as I11Receipt,
        EffectRequest as I11Request, IntegerAmount, Lineage as I11Lineage,
        TransportReceipt as I11Ack,
    };
    let arguments = Arguments {
        amount: IntegerAmount {
            kind: "integer".to_owned(),
            value: "1200".to_owned(),
        },
    };
    let receipt = I11Receipt {
        contract_version: "filament.effect-decision/v1".to_owned(),
        decision: Decision {
            action: "refund:RF1".to_owned(),
            actor: "fixture/operator".to_owned(),
            identity: "decision:D1".to_owned(),
            parameters: arguments.clone(),
            result: "result:R1".to_owned(),
            subject: "order:O1".to_owned(),
            time_ns: "0".to_owned(),
        },
        authority_grant: I11Grant {
            action: "refund:RF1".to_owned(),
            actor: "fixture/operator".to_owned(),
            expiry_ns: "1000".to_owned(),
            rights: vec!["refund".to_owned()],
            scope: "order:O1/refunds".to_owned(),
            subject: "order:O1".to_owned(),
        },
        idempotency_key: r#"["fixture/refund-adapter/1","decision:D1","refund:RF1"]"#.to_owned(),
        effect_request: I11Request {
            adapter: "fixture/refund-adapter/1".to_owned(),
            arguments,
            identity: "request:Q1".to_owned(),
            operation: "refund".to_owned(),
        },
        transport_receipt: I11Ack {
            adapter: "fixture/refund-adapter/1".to_owned(),
            identity: "receipt:T1".to_owned(),
            kind: "accepted".to_owned(),
            request: "request:Q1".to_owned(),
            time_ns: "1".to_owned(),
        },
        lineage: I11Lineage::default(),
    };
    let bytes = canonical(&serde_json::to_value(&receipt).expect("receipt value"));
    let mut case = fsl::Case::example();
    case.select_receipt("i11-receipt", &bytes);
    let message = effect_decision_refusal(&case.analyze());
    assert!(
        message.starts_with("effect-decision wrong-decision"),
        "{message}"
    );
    assert!(message.contains("/decision"), "{message}");
}

#[test]
#[trace("FSpec-FR-182-AC-12")]
fn malformed_or_ambiguous_post_state_projection_is_refused() {
    use filament_integration::effect::observation::{
        receiver_fields, ObservationProjectionInvalid,
    };

    let outcome = fsl::Case::example().analyze();
    let prefix = outcome.document["items"][0]["counterexample"]["prefix"]
        .as_array()
        .expect("prefix")
        .clone();
    let receiver = fsl::recommendation(&outcome)["receiver"].clone();
    let before = receiver_fields(&prefix[0]["post_state"], &receiver, &["value"]).expect("advise");
    let after = receiver_fields(&prefix[1]["post_state"], &receiver, &["value"]).expect("apply");
    assert_eq!(before["value"], json!({"type": "integer", "value": "0"}));
    assert_eq!(after["value"], json!({"type": "integer", "value": "1"}));

    let decoded = |locus: &Value| -> Value {
        let locus = fsl_replay::shared_wire::StateLocus::read(locus).expect("locus");
        serde_json::from_slice(locus.key().as_bytes()).expect("state")
    };
    let encode = |state: &Value| -> Value {
        let key = fsl_eval::simulation::StateKey::from_canonical_bytes(canonical(state));
        json!({"key": fsl_replay::shared_wire::state_key_text(&key)})
    };
    let state = decoded(&prefix[1]["post_state"]);
    let objects = "/semantic/entries/0/value/entries";

    let mut ambiguous = state.clone();
    let object = ambiguous
        .pointer(&format!("{objects}/0"))
        .expect("object")
        .clone();
    ambiguous
        .pointer_mut(objects)
        .and_then(Value::as_array_mut)
        .expect("objects")
        .push(object);
    let mut duplicated = state.clone();
    let fields = format!("{objects}/0/value/fields");
    let field = duplicated
        .pointer(&format!("{fields}/0"))
        .expect("field")
        .clone();
    duplicated
        .pointer_mut(&fields)
        .and_then(Value::as_array_mut)
        .expect("fields")
        .push(field);
    let mut other = receiver.clone();
    other["identity"] = json!("6f74686572");

    let post = &prefix[1]["post_state"];
    for (locus, receiver, field, expected) in [
        (
            json!({"key": "not base64!"}),
            &receiver,
            "value",
            ObservationProjectionInvalid::MalformedKey,
        ),
        (
            json!({"key": post["key"], "extra": 1}),
            &receiver,
            "value",
            ObservationProjectionInvalid::MalformedKey,
        ),
        (
            encode(&json!({"semantic": 1})),
            &receiver,
            "value",
            ObservationProjectionInvalid::MalformedKey,
        ),
        (
            post.clone(),
            &other,
            "value",
            ObservationProjectionInvalid::MissingObject,
        ),
        (
            encode(&ambiguous),
            &receiver,
            "value",
            ObservationProjectionInvalid::AmbiguousObject,
        ),
        (
            post.clone(),
            &receiver,
            "limit",
            ObservationProjectionInvalid::MissingField,
        ),
        (
            encode(&duplicated),
            &receiver,
            "value",
            ObservationProjectionInvalid::DuplicateField,
        ),
    ] {
        assert_eq!(
            receiver_fields(&locus, receiver, &[field]),
            Err(expected),
            "{locus}"
        );
    }
}

/// The Review re-entry item for one observer recording, in recording mode
/// (no `temporal`), with an empty lifecycle so FSL reaches root admission and
/// stops before any lifecycle matching can establish an effect.
fn review_recording_case(root: Value) -> fsl::Case {
    let instance =
        json!({"authority": "workflow-host", "kind": "workflow-instance", "identity": [1, 2]});
    let identity = json!({"authority": "counter-observer", "identity": "review-recording"});
    let mut case = fsl::Case::example();
    case.select_document(
        "review-recording.json",
        &json!({
            "format": "filament.protocol-recording/1",
            "identity": identity,
            "protocol": "Review",
            "execution_instance": instance,
            "observations": [],
            "local_order": {},
            "correlations": [],
            "lifecycle": {"initial_state": 0, "prefix": [], "bindings": [],
                "horizon": {"observations": 0, "checkpoint": 0}},
            "closure": {"state": "open", "premises": []}
        }),
    );
    case.request["request"]["items"] = json!([{
        "claim": "Review",
        "kind": "global-conformance",
        "recording": identity,
        "execution_instance": instance,
        "assessed_root": root
    }]);
    case
}

#[test]
#[trace("FSpec-FR-182-AC-12", "FSpec-FR-331-AC-52", "FSpec-FR-331-AC-53")]
fn assessed_root_is_admitted_before_lifecycle_matching() {
    use filament_integration::effect::observation::UnreadableReceiver;
    use filament_integration::effect::DocumentReference;

    let record = fsl::recommendation(&fsl::Case::example().analyze());
    let observation = DocumentReference {
        authority: "example".to_owned(),
        identity: "recommendation-source-post".to_owned(),
    };
    let root =
        admitted_assessed_root(&record["receiver"], &observation).expect("FSL writes the root");
    let mut other = record["receiver"].clone();
    other["identity"] = json!("6f7468657");
    assert_eq!(
        admitted_assessed_root(&other, &observation),
        Err(UnreadableReceiver::Invalid)
    );
    other["identity"] = json!("6f74686572");
    let other_root = admitted_assessed_root(&other, &observation).expect("FSL writes another root");

    let admitted = review_recording_case(root.clone()).analyze();
    let item = &admitted.document["items"][0];
    assert_eq!(item["request"]["assessed_root"], root, "{item}");
    assert_ne!(item["record"]["result"], "declined", "{item}");
    assert_eq!(item["category"], "inconclusive", "{item}");
    assert_eq!(item["global"]["cause"], "open-history", "{item}");
    assert!(
        item["obligations"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()),
        "{item}"
    );
    assert_eq!(admitted.exit, 22, "{}", admitted.document);

    // A root naming another object of the same type is declined at root
    // admission, before any obligation is assessed.
    let refused = review_recording_case(other_root.clone()).analyze();
    let item = &refused.document["items"][0];
    assert_eq!(item["request"]["assessed_root"], other_root, "{item}");
    assert_eq!(item["category"], "refusal", "{item}");
    assert_eq!(item["record"]["result"], "declined", "{item}");
    assert_eq!(
        item["record"]["cause"]["code"], "invalid_runtime_input",
        "{item}"
    );
    assert!(item.get("obligations").is_none(), "{item}");
    assert_eq!(refused.exit, 20, "{}", refused.document);
}

#[path = "effect_adapter/observed.rs"]
mod observed;

#[path = "effect_adapter/store.rs"]
mod store;

#[path = "effect_adapter/authority.rs"]
mod authority;
