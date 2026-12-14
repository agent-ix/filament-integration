// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Isolated, caller-owned I11 execution for the closed refund fixture policy.
//!
//! FSpec FR-182 and FR-329 own authorization, idempotency and receipt attribution.
//! These fixture types deliberately do not define a general authority protocol.
#![forbid(unsafe_code)]

mod facade;
mod model;
pub mod observation;
mod store;

pub use facade::{
    I11ExecutionFault, I11InputError, I11InvocationRefusal, I11InvocationSuccess, I11Observation,
    I11ProjectionError, I11StepResult, IsolatedI11Facade, PreparedI11Input,
};

pub use model::{
    Arguments, AuthorityGrant, Decision, EffectDecisionReceipt, EffectRequest, IntegerAmount,
    Lineage, TransportReceipt,
};
pub use store::{
    AuthorizedRequest, HistoryEvent, I11HistorySnapshot, I11HistoryStore, StoredDocument,
};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

/// Explicit native resource ceilings, applied before decoding, writes or calls.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct I11Limits {
    /// Maximum bytes in one supplied or committed document.
    pub max_document_bytes: u64,
    /// Maximum total committed history bytes, including transport records.
    pub max_history_bytes: u64,
    /// Maximum durable history events.
    pub max_history_events: u64,
    /// Maximum actual isolated transport invocations.
    pub max_transport_calls: u64,
}

impl I11Limits {
    /// Clamp caller limits to this fixture owner's implementation ceilings.
    pub fn effective(self) -> Self {
        Self {
            max_document_bytes: self.max_document_bytes.min(1024 * 1024),
            max_history_bytes: self.max_history_bytes.min(8 * 1024 * 1024),
            max_history_events: self.max_history_events.min(256),
            max_transport_calls: self.max_transport_calls.min(16),
        }
    }
}

/// Measured durable work, reconstructed from the store rather than intended calls.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct I11Usage {
    /// Actual committed bytes, including the isolated transport record.
    pub history_bytes: u64,
    /// Actual durable history event files.
    pub history_events: u64,
    /// Actual isolated transport invocations recorded at their call boundary.
    pub transport_calls: u64,
}

/// Operational failures never constitute an authorization refusal.
#[derive(Debug, thiserror::Error)]
pub enum I11Fault {
    /// An explicitly configured resource bound was reached.
    #[error("I11 resource bound reached: {0:?}")]
    Limit(I11Limit),
    /// Durable storage could not complete its acknowledged boundary.
    #[error("I11 storage: {0}")]
    Io(#[from] std::io::Error),
    /// Shared canonical admission failed.
    #[error("I11 canonical reader: {0}")]
    Read(#[from] filament_canonical::ReadError),
    /// Shared canonical encoding failed.
    #[error("I11 canonical writer: {0}")]
    Canonical(#[from] filament_canonical::Error),
    /// The typed fixture or persisted event failed decoding.
    #[error("I11 typed document: {0}")]
    Decode(#[from] serde_json::Error),
    /// Canonical equality is mandatory at admission.
    #[error("I11 document is not canonical")]
    Noncanonical,
    /// Stored state cannot be interpreted as an actual execution history.
    #[error("I11 invalid durable history")]
    InvalidHistory,
    /// A supplied caller input (such as a clock instant) cannot be parsed.
    #[error("I11 invalid caller input")]
    InvalidInput,
    /// The selected manifest is outside this closed fixture policy.
    #[error("I11 unsupported fixture manifest")]
    Manifest,
    /// Cancellation prevents further work.
    #[error("I11 execution cancelled")]
    Cancelled,
    /// Bounded collection allocation was unavailable.
    #[error("I11 allocation unavailable")]
    Allocation,
    /// A listed input reference is invalid or escapes its admitted root.
    #[error("I11 inadmissible input reference")]
    InputReference,
    /// Native business-evidence admission failed independently of transport.
    #[error("{0}")]
    Observation(#[from] observation::QObsFault),
    /// Original operational failure with every acquired native execution fact.
    #[error("I11 execution: {0}")]
    Execution(Box<I11ExecutionFault>),
}

impl From<crate::effect::store::LogFault> for I11Fault {
    fn from(fault: crate::effect::store::LogFault) -> Self {
        use crate::effect::store::LogFault;
        match fault {
            LogFault::Io(error) => Self::Io(error),
            LogFault::Limit(limit) => Self::Limit(limit),
            LogFault::InvalidHistory => Self::InvalidHistory,
            LogFault::Allocation => Self::Allocation,
        }
    }
}

/// A distinct resource boundary, retained as a native operational condition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum I11Limit {
    /// One document exceeds the selected byte ceiling.
    DocumentBytes,
    /// All committed documents exceed the selected byte ceiling.
    HistoryBytes,
    /// Another event would exceed the selected event ceiling.
    HistoryEvents,
    /// Another real transport call would exceed the selected call ceiling.
    TransportCalls,
}

/// Native refusal reasons specific to the selected refund policy.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum I11RefusalReason {
    /// The supplied grant does not authorize the unchanged decision.
    AuthorityMismatch,
    /// Dispatch does not precede the supplied grant expiry.
    Expired,
    /// The request differs from the immutable approved action parameters.
    ApprovedRequestMismatch,
    /// The supplied key differs from the shared JCS three-string tuple text.
    KeyMismatch,
    /// A retained key was already bound to different immutable inputs.
    KeyConflict,
    /// The supplied receipt cannot be attributed to this request and adapter.
    ReceiptMismatch,
}

/// Native policy refusal plus actual state at the refusal boundary.
#[derive(Debug)]
pub struct I11Refusal {
    /// Exact policy condition selected by the real authorization path.
    pub reason: I11RefusalReason,
    /// Actual typed inputs refused, distinct from any prior successful binding.
    pub attempt: I11Attempt,
    /// Actual durable state, including any earlier successful attempt.
    pub history: I11HistorySnapshot,
}

/// A successful authorization/reconciliation retains its native receipt.
#[derive(Debug)]
pub struct I11Success {
    /// Typed FR-329 receipt generated only after real execution/reconciliation.
    pub receipt: EffectDecisionReceipt,
    /// Actual shared canonical receipt document, not a display representation.
    pub receipt_document: filament_canonical::Document,
    /// Exact canonical receipt bytes.
    pub receipt_bytes: Vec<u8>,
    /// Actual durable state after the operation.
    pub history: I11HistorySnapshot,
}

impl Serialize for I11Success {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("I11Success", 3)?;
        state.serialize_field("receipt", &self.receipt)?;
        state.serialize_field("receipt_bytes", &self.receipt_bytes)?;
        state.serialize_field("history", &self.history)?;
        state.end()
    }
}

impl Serialize for I11Refusal {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("I11Refusal", 3)?;
        state.serialize_field("reason", &self.reason)?;
        state.serialize_field("attempt", &self.attempt)?;
        state.serialize_field("history", &self.history)?;
        state.end()
    }
}

/// Immutable supplied inputs for one actual authorize/reconcile operation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct I11Attempt {
    /// Closed manifest selection; no ambient adapter lookup is performed.
    pub manifest: String,
    /// Supplied immutable formal decision.
    pub decision: Decision,
    /// Supplied grant; this implementation never mints authority.
    pub authority_grant: AuthorityGrant,
    /// Exact JCS tuple text, not a hash.
    pub idempotency_key: String,
    /// Typed request to authorize.
    pub effect_request: EffectRequest,
    /// Supplied isolated local transport response.
    pub transport_receipt: TransportReceipt,
    /// Explicit fixture monotonic nanoseconds; no wall clock is read.
    pub now_ns: String,
}

/// Authorizes against the selected fixture policy before any store mutation.
///
/// The fixed policy checks run before the stored key binding on purpose: the
/// independent packet (`tests/fixtures/i11/native-facade/changed-amount-observation.expected.json`,
/// field-proof.md) expects the changed 1201 request against approved D1 1200 to
/// refuse as `approved_request_mismatch`, before any existing-key check, with no
/// further dispatch. Under this closed policy every field other than `now_ns` is
/// fixed, so the stored-binding `KeyConflict` check in the store is a defence
/// that this policy cannot reach through `authorize`; it is tested directly.
#[implements("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
fn authorize(
    attempt: &I11Attempt,
    limits: I11Limits,
) -> Result<Option<I11RefusalReason>, I11Fault> {
    if attempt.manifest != "refund-fixture/1" {
        return Err(I11Fault::Manifest);
    }
    let decision = &attempt.decision;
    let grant = &attempt.authority_grant;
    let request = &attempt.effect_request;
    if grant.actor != decision.actor
        || grant.action != decision.action
        || grant.subject != decision.subject
        || grant.scope != "order:O1/refunds"
        || grant.rights != ["refund"]
        || decision.actor != "fixture/operator"
        || decision.subject != "order:O1"
        || decision.action != "refund:RF1"
        || grant.expiry_ns != "1000"
    {
        return Ok(Some(I11RefusalReason::AuthorityMismatch));
    }
    let now = attempt
        .now_ns
        .parse::<i128>()
        .map_err(|_| I11Fault::InvalidInput)?;
    let expiry = grant
        .expiry_ns
        .parse::<i128>()
        .map_err(|_| I11Fault::InvalidInput)?;
    if now >= expiry {
        return Ok(Some(I11RefusalReason::Expired));
    }
    if decision.parameters.amount.kind != "integer"
        || decision.parameters.amount.value != "1200"
        || request.arguments != decision.parameters
        || request.operation != "refund"
        || request.adapter != "fixture/refund-adapter/1"
        || request.identity != "request:Q1"
        || decision.identity != "decision:D1"
        || decision.result != "result:R1"
        || decision.time_ns != "0"
    {
        return Ok(Some(I11RefusalReason::ApprovedRequestMismatch));
    }
    let tuple = [&request.adapter, &decision.identity, &decision.action];
    let key_value = serde_json::to_value(tuple)?;
    let key = filament_canonical::to_vec(
        &key_value,
        filament_canonical::Limits::new(limits.max_document_bytes),
    )?;
    if key != attempt.idempotency_key.as_bytes() {
        return Ok(Some(I11RefusalReason::KeyMismatch));
    }
    let receipt = &attempt.transport_receipt;
    if receipt.request != request.identity
        || receipt.adapter != request.adapter
        || receipt.kind != "accepted"
        || receipt.identity != "receipt:T1"
        || receipt.time_ns != "1"
    {
        return Ok(Some(I11RefusalReason::ReceiptMismatch));
    }
    Ok(None)
}

fn canonical<T: Serialize>(value: &T, limits: I11Limits) -> Result<Vec<u8>, I11Fault> {
    let value = serde_json::to_value(value)?;
    Ok(filament_canonical::to_vec(
        &value,
        filament_canonical::Limits::new(limits.max_document_bytes),
    )?)
}

// Generic strict canonical decode shared by every reader here. It is not tagged:
// it implements no single acceptance criterion (FSL-FR-1061-AC-6, the unlisted
// provision refusal, is enforced by the shared listed-input stager).
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], limits: I11Limits) -> Result<T, I11Fault> {
    let document = filament_canonical::read(bytes, limits.max_document_bytes)?;
    if filament_canonical::to_vec(
        &document,
        filament_canonical::Limits::new(limits.max_document_bytes),
    )? != bytes
    {
        return Err(I11Fault::Noncanonical);
    }
    Ok(serde_json::from_slice(bytes)?)
}
