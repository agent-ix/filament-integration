// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Writer and reader types of the adapter's inputs, history and FR-329 receipt.
//!
//! The FR-822 recommendation record is FSL's document; it stays an opaque
//! canonical JSON value here and is never redeclared.

use std::fmt;

use ix_trace_rs::implements;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// The FR-329 receipt contract version.
pub const RECEIPT_VERSION: &str = "filament.effect-decision/v1";

/// A supplied instant in caller-defined integer units, written as decimal text.
///
/// The text form keeps large values exact under RFC 8785. Only the shortest
/// decimal spelling is admitted, so every instant has one canonical encoding.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Instant(pub u64);

impl fmt::Display for Instant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl Serialize for Instant {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Instant {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let value: u64 = text
            .parse()
            .map_err(|_| D::Error::custom("an instant is decimal text"))?;
        if value.to_string() != text {
            return Err(D::Error::custom("an instant has one decimal spelling"));
        }
        Ok(Self(value))
    }
}

/// A `{authority, identity}` document reference.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentReference {
    /// Authority that issued the document.
    pub authority: String,
    /// Identity of the document under that authority.
    pub identity: String,
}

/// The FR-287 workflow-instance key of a workflow subject.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowInstance {
    /// Authority that issued the instance key.
    pub authority: String,
    /// Exactly `workflow-instance`.
    pub kind: String,
    /// Instance identity octets.
    pub identity: Vec<u8>,
}

/// One approved decision occurrence (FR-182): the result that emitted the
/// recommendation and the workflow instance it belongs to.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Occurrence {
    /// The analysis result document that emitted the record.
    pub result: DocumentReference,
    /// The workflow instance of the subject.
    pub instance: WorkflowInstance,
}

impl Occurrence {
    #[implements("FSpec-FR-287-AC-2", "FSpec-FR-287-AC-6")]
    pub(super) fn well_formed(&self) -> bool {
        self.instance.kind == "workflow-instance"
            && !self.instance.authority.is_empty()
            && !self.instance.identity.is_empty()
            && !self.result.authority.is_empty()
            && !self.result.identity.is_empty()
    }
}

/// A trusted human or policy approval of one exact recommendation (FR-182).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    /// Approver identity.
    pub actor: String,
    /// Decision instant.
    pub decided: Instant,
    /// The exact canonical FR-822 recommendation record approved.
    pub recommendation: Value,
    /// The approved decision occurrence.
    pub occurrence: Occurrence,
}

/// A supplied authority grant; the adapter never mints one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorityGrant {
    /// Granted actor; must be the approving actor.
    pub actor: String,
    /// Granted action; must be the manifest entry's effect.
    pub action: String,
    /// Granted subject; must be the recommendation's canonical receiver.
    pub subject: Value,
    /// Granted scope text.
    pub scope: String,
    /// Granted rights.
    pub rights: Vec<String>,
    /// First instant the grant holds.
    pub issued: Instant,
    /// Exclusive expiry instant.
    pub expiry: Instant,
}

/// The approval members a receipt carries inside its grant (FR-835).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRecord {
    /// Approver identity.
    pub actor: String,
    /// Decision instant.
    pub decided: Instant,
    /// Approved decision occurrence.
    pub occurrence: Occurrence,
}

/// The receipt's `authority_grant` in the FR-835 spelling.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GrantRecord {
    /// Granted actor.
    pub actor: String,
    /// Granted action.
    pub action: String,
    /// Granted subject.
    pub subject: Value,
    /// Granted scope.
    pub scope: String,
    /// Granted rights.
    pub rights: Vec<String>,
    /// First instant the grant holds.
    pub issued: Instant,
    /// Exclusive expiry instant.
    pub expiry: Instant,
    /// The approval the grant was used under.
    pub approval: ApprovalRecord,
}

/// The adapter-derived effect request (FR-182, FR-835).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectRequest {
    /// The manifest's adapter identity.
    pub adapter: String,
    /// The manifest entry's effect.
    pub operation: String,
    /// The approved record's arguments, unchanged.
    pub arguments: Value,
    /// The request identity, equal to the idempotency key.
    pub identity: String,
}

/// The kind an admitted acknowledgement carries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AckKind {
    /// The transport accepted the request.
    Accepted,
    /// The transport rejected the request.
    Rejected,
}

/// A transport acknowledgement `{adapter, request, identity, kind, time}`.
///
/// `kind` stays text so an unknown kind reaches intake and is refused there.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TransportAck {
    /// Adapter the acknowledgement attributes.
    pub adapter: String,
    /// Request identity it acknowledges.
    pub request: String,
    /// Acknowledgement identity.
    pub identity: String,
    /// `accepted` or `rejected`.
    pub kind: String,
    /// Acknowledgement instant.
    pub time: Instant,
}

impl TransportAck {
    /// The admitted kind, `None` for any other text.
    pub fn ack_kind(&self) -> Option<AckKind> {
        match self.kind.as_str() {
            "accepted" => Some(AckKind::Accepted),
            "rejected" => Some(AckKind::Rejected),
            _ => None,
        }
    }
}

/// Relations built from the adapter's recorded events.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lineage {
    /// Instants of identical redeliveries of the approval.
    pub retries: Vec<Instant>,
    /// Identities of identical acknowledgement redeliveries.
    pub duplicates: Vec<String>,
    /// Supersession identities; this adapter records none.
    pub supersessions: Vec<String>,
    /// Refusal relations; a refusal writes no event, so none are recorded.
    pub refusals: Vec<String>,
}

/// The FR-329 receipt in the FR-835 manifest-scoped spelling.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDecisionReceipt {
    /// Exactly [`RECEIPT_VERSION`].
    pub contract_version: String,
    /// The approved FR-822 recommendation record.
    pub decision: Value,
    /// The grant and the approval it was used under.
    pub authority_grant: GrantRecord,
    /// The FR-182 key.
    pub idempotency_key: String,
    /// The derived request.
    pub effect_request: EffectRequest,
    /// The admitted accepted acknowledgement.
    pub transport_receipt: TransportAck,
    /// The attributed post snapshot, absent until the effect was observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect_observation: Option<DocumentReference>,
    /// Recorded relations.
    pub lineage: Lineage,
}
