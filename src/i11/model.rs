// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Shared writer/reader types for the closed refund fixture's FR-329 objects.

use serde::{Deserialize, Serialize};

/// Exact integer action argument; its decimal string avoids a floating amount.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntegerAmount {
    /// Fixture value type, required to be `integer` by authorization.
    #[serde(rename = "type")]
    pub kind: String,
    /// Exact decimal cents.
    pub value: String,
}

/// Closed refund operation arguments, shared by decision and request.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// Exact integer cents approved by the decision.
    pub amount: IntegerAmount,
}

/// Supplied immutable decision; no upstream evaluation is fabricated here.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// Recommended action identity.
    pub action: String,
    /// Actor named by the supplied decision.
    pub actor: String,
    /// Decision identity, distinct from result/request/receipt.
    pub identity: String,
    /// Immutable approved arguments.
    pub parameters: Arguments,
    /// Supplied result identity.
    pub result: String,
    /// Subject to authorize.
    pub subject: String,
    /// Explicit decision instant.
    pub time_ns: String,
}

/// Supplied fixture authority grant, never synthesized by execution.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorityGrant {
    /// Authorized action.
    pub action: String,
    /// Authorized actor.
    pub actor: String,
    /// Exclusive expiry in fixture nanoseconds.
    pub expiry_ns: String,
    /// Exact granted rights.
    pub rights: Vec<String>,
    /// Exact granted scope.
    pub scope: String,
    /// Authorized subject.
    pub subject: String,
}

/// One stable request identity and its complete immutable canonical content.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectRequest {
    /// Selected adapter identity.
    pub adapter: String,
    /// Typed operation parameters.
    pub arguments: Arguments,
    /// Stable effect request identity.
    pub identity: String,
    /// Operation selected by the fixture manifest.
    pub operation: String,
}

/// Transport acknowledgement, deliberately distinct from business observation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TransportReceipt {
    /// Adapter attribution.
    pub adapter: String,
    /// Receipt identity.
    pub identity: String,
    /// Delivery/acceptance disposition.
    pub kind: String,
    /// Exact attributed request identity.
    pub request: String,
    /// Explicit transport acknowledgement instant.
    pub time_ns: String,
}

/// Ordered relations recorded by actual reconcile operations.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lineage {
    /// Canonical instants of identical retries of the same request.
    pub retries: Vec<String>,
    /// Duplicate receipt identities, when actually encountered.
    pub duplicates: Vec<String>,
    /// Explicit supersession identities; this fixture creates none.
    pub supersessions: Vec<String>,
    /// Native refusal relations; failed preauthorization creates no request.
    pub refusals: Vec<String>,
}

/// The actual FR-329 receipt emitted by this fixture owner.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDecisionReceipt {
    /// Exact version selected by FR-329.
    pub contract_version: String,
    /// Original immutable decision.
    pub decision: Decision,
    /// Original supplied grant.
    pub authority_grant: AuthorityGrant,
    /// JCS tuple text bound to the request.
    pub idempotency_key: String,
    /// Original canonical authorized request.
    pub effect_request: EffectRequest,
    /// Actual attributed local transport acknowledgement.
    pub transport_receipt: TransportReceipt,
    /// Actual ordered reconciliation relations.
    pub lineage: Lineage,
}
