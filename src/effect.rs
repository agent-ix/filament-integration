// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! General authorized effect adapter for typed protocol recommendations.
//!
//! FSpec FR-182 owns the approval, authorization order, occurrence key,
//! delivery and acknowledgement intake; FR-835 owns the manifest, the
//! transport obligation and the receipt spelling; FR-329 owns the receipt
//! envelope. The adapter acts only on a supplied, approved recommendation: it
//! evaluates nothing, reads no clock and never mints authority. Delivery and
//! observed business effect are separate: an accepted acknowledgement yields a
//! receipt without `effect_observation` and never advances a workflow.
#![forbid(unsafe_code)]

mod adapter;
mod manifest;
mod model;
pub mod observation;

pub(crate) mod store;

pub use adapter::{
    AckRefusal, Authorization, AuthorizationRefusal, DeliveryOutcome, EffectAdapter, EffectEvent,
    EffectFault, EffectTransport, Receipt, StoredEvent, TransportAnswer, TransportFault,
};
pub use manifest::{EffectAdapterManifest, ManifestInvalid, ManifestOperation, MANIFEST_VERSION};
pub use model::{
    AckKind, Approval, ApprovalRecord, AuthorityGrant, DocumentReference, EffectDecisionReceipt,
    EffectRequest, GrantRecord, Instant, Lineage, Occurrence, TransportAck, WorkflowInstance,
    RECEIPT_VERSION,
};
