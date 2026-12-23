// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FSpec FR-182: authorization, occurrence keys, delivery and acknowledgement
//! intake over one append-only history directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use filament_exact::{Bounds, Stop, StorageBudget};
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::manifest::{EffectAdapterManifest, ManifestOperation};
use super::model::{
    AckKind, Approval, ApprovalRecord, AuthorityGrant, EffectDecisionReceipt, EffectRequest,
    GrantRecord, Instant, Lineage, TransportAck, RECEIPT_VERSION,
};
use super::observation::{
    ObservationEvidence, ObservationOutcome, ObservationRefusal, OriginRecording,
};
use super::store::{self as log, LogFault};
use crate::i11::{I11Limit, I11Limits};

/// Operational failures; never an authorization or intake refusal.
#[derive(Debug, thiserror::Error)]
pub enum EffectFault {
    /// The request's kernel bounds or cancellation stopped an operation.
    #[error("effect adapter request stopped: {0:?}")]
    Stop(Stop),
    /// An explicitly configured resource bound was reached; nothing was written.
    #[error("effect adapter resource bound reached: {0:?}")]
    Limit(I11Limit),
    /// Durable storage could not complete its acknowledged boundary.
    #[error("effect adapter storage: {0}")]
    Io(#[from] std::io::Error),
    /// Canonical admission of a stored document failed.
    #[error("effect adapter canonical reader: {0}")]
    Read(#[from] filament_canonical::ReadError),
    /// Canonical encoding failed.
    #[error("effect adapter canonical writer: {0}")]
    Canonical(#[from] filament_canonical::Error),
    /// A stored event failed typed decoding.
    #[error("effect adapter typed document: {0}")]
    Decode(#[from] serde_json::Error),
    /// A stored event is not in its canonical encoding.
    #[error("effect adapter document is not canonical")]
    Noncanonical,
    /// Stored state is not a history this adapter could have written.
    #[error("effect adapter invalid durable history")]
    InvalidHistory,
    /// Bounded collection allocation was unavailable.
    #[error("effect adapter allocation unavailable")]
    Allocation,
    /// The recommendation or occurrence is malformed, or the supplied
    /// instant precedes the key's pending record.
    #[error("effect adapter invalid caller input")]
    InvalidInput,
    /// The recording is outside the authorized observer or instance.
    #[error("recovery recording refused: {0:?}")]
    RecoveryRefused(ObservationRefusal),
    /// No pending record exists for the key.
    #[error("effect adapter unknown key")]
    UnknownKey,
    /// The transport refused the request as different content under its
    /// identity, which the adapter never sends.
    #[error("transport refused the request content under its identity")]
    TransportConflict,
}

impl From<LogFault> for EffectFault {
    fn from(fault: LogFault) -> Self {
        match fault {
            LogFault::Io(error) => Self::Io(error),
            LogFault::Limit(limit) => Self::Limit(limit),
            LogFault::InvalidHistory => Self::InvalidHistory,
            LogFault::Allocation => Self::Allocation,
        }
    }
}

/// Ordered FR-182 and FR-835 authorization refusals; each writes nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthorizationRefusal {
    /// The recommendation differs from the approved one.
    ApprovalMismatch,
    /// No manifest entry admits the recommendation's operation.
    OperationNotInManifest,
    /// The approving actor is not one of the entry's approvers.
    UnapprovedActor,
    /// The grant's actor, action or subject does not match.
    AuthorityMismatch,
    /// The grant's scope differs from the entry's.
    ScopeMismatch,
    /// The grant lacks one of the entry's rights.
    RightsMissing,
    /// The grant does not hold over the decision and the attempt.
    Expired,
    /// The occurrence is already bound to different inputs.
    KeyConflict,
}

/// Acknowledgement intake refusals; each writes nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AckRefusal {
    /// `kind` is neither `accepted` nor `rejected`.
    UnknownKind,
    /// The acknowledgement identity is empty.
    EmptyIdentity,
    /// Another request or adapter, or a time after the intake instant.
    ReceiptMismatch,
    /// The key has no dispatch record, so nothing can be acknowledged.
    NotDispatched,
    /// A time before the key's first dispatch.
    StaleReceipt,
    /// A second acknowledgement that differs from the admitted one.
    AckConflict,
}

/// The result of [`EffectAdapter::authorize`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Authorization {
    /// A pending record holds the key; `retry` marks an identical redelivery.
    Admitted {
        /// The FR-182 key, also the request identity.
        key: String,
        /// True when the occurrence was already pending.
        retry: bool,
    },
    /// Refused before any write.
    Refused(AuthorizationRefusal),
}

/// A produced FR-329 receipt and its canonical bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    /// The typed receipt.
    pub receipt: EffectDecisionReceipt,
    /// Its canonical bytes.
    pub bytes: Vec<u8>,
}

/// Delivery outcome of a key, separate from any observed business effect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryOutcome {
    /// An accepted acknowledgement was admitted. Only a later observed
    /// event can add an effect observation to this receipt.
    Delivered(Box<Receipt>),
    /// A rejected acknowledgement was admitted; no receipt is produced.
    DeliveryRejected(TransportAck),
    /// The transport answered in-flight or failed; the key stays pending for a
    /// later resend by the same identity.
    UncertainDelivery,
    /// The acknowledgement was refused before any write.
    Refused(AckRefusal),
}

/// The answer of a transport that meets the FR-835 transport obligation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransportAnswer {
    /// The decided outcome: the first acknowledgement, byte for byte on repeats.
    Acknowledged(TransportAck),
    /// The identity is held but its outcome is not decided yet.
    InFlight,
    /// Different canonical content under a held identity; nothing applied.
    ContentConflict,
}

/// A transport failure; the delivery stays uncertain.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("transport unavailable")]
pub struct TransportFault;

/// The adapter's outbound port. An implementation SHALL deduplicate atomically
/// by request identity together with the canonical request (FR-835).
pub trait EffectTransport {
    /// Send one request.
    ///
    /// # Errors
    /// [`TransportFault`] when the transport cannot answer.
    fn send(&mut self, request: &EffectRequest) -> Result<TransportAnswer, TransportFault>;
}

/// One persisted adapter event.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum EffectEvent {
    /// The authorized occurrence, committed before any dispatch.
    Pending {
        /// Exact operation terms, including the observer trusted at authorization.
        entry: Box<ManifestOperation>,
        /// A compensating approval has its own occurrence and request.
        compensation: bool,
        /// FR-182 key.
        key: String,
        /// The full approval.
        approval: Box<Approval>,
        /// The supplied grant.
        grant: Box<AuthorityGrant>,
        /// The derived request.
        request: EffectRequest,
        /// Authorization instant.
        at: Instant,
    },
    /// The evidence that advanced this occurrence, checked again on reopen.
    Observed {
        /// FR-182 key.
        key: String,
        /// The attributed recording and the documents used to reconcile it.
        evidence: Box<ObservationEvidence>,
    },
    /// An identical redelivery of the approval.
    Retry {
        /// FR-182 key.
        key: String,
        /// Redelivery instant.
        at: Instant,
    },
    /// Write-ahead record of one send attempt.
    Dispatching {
        /// FR-182 key.
        key: String,
        /// Attempt instant.
        at: Instant,
    },
    /// The first admitted acknowledgement.
    Received {
        /// FR-182 key.
        key: String,
        /// The admitted acknowledgement.
        ack: TransportAck,
        /// Intake instant.
        at: Instant,
    },
    /// A canonically identical acknowledgement redelivery.
    Duplicate {
        /// FR-182 key.
        key: String,
        /// The redelivered acknowledgement.
        ack: TransportAck,
        /// Intake instant.
        at: Instant,
    },
}

impl EffectEvent {
    fn key(&self) -> &str {
        match self {
            Self::Pending { key, .. }
            | Self::Observed { key, .. }
            | Self::Retry { key, .. }
            | Self::Dispatching { key, .. }
            | Self::Received { key, .. }
            | Self::Duplicate { key, .. } => key,
        }
    }
}

/// One committed event and its exact bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredEvent {
    /// File name in commit order.
    pub name: String,
    /// Exact persisted bytes.
    pub bytes: Vec<u8>,
    /// The decoded event.
    pub event: EffectEvent,
}

struct KeyState {
    compensation: bool,
    observed: Option<usize>,
    approval: Approval,
    grant: AuthorityGrant,
    request: EffectRequest,
    pending_at: Instant,
    retries: Vec<Instant>,
    first_dispatch: Option<Instant>,
    ack: Option<TransportAck>,
    duplicates: Vec<String>,
}

struct Derived {
    key: String,
    request: EffectRequest,
    entry: Box<ManifestOperation>,
}

/// One adapter bound to one admitted manifest and one exclusively owned
/// append-only history directory.
///
/// Precondition: the `now` supplied to [`Self::authorize`], [`Self::dispatch`]
/// and [`Self::deliver_ack`] never decreases across calls, so an
/// acknowledgement refused before the first dispatch stays stale after it.
pub struct EffectAdapter {
    manifest: EffectAdapterManifest,
    root: PathBuf,
    limits: I11Limits,
    events: Vec<StoredEvent>,
    keys: BTreeMap<String, KeyState>,
    occurrences: BTreeMap<Vec<u8>, String>,
    dispatches: u64,
}

impl EffectAdapter {
    /// Bind an admitted manifest to an existing, empty, owned directory.
    ///
    /// # Errors
    /// [`EffectFault`] when the directory is not empty or not a directory.
    pub fn create_in(
        root: &Path,
        manifest: EffectAdapterManifest,
        limits: I11Limits,
    ) -> Result<Self, EffectFault> {
        log::require_empty_dir(root)?;
        Ok(Self::empty(root, manifest, limits))
    }

    /// Reopen from the committed bytes alone. Every stored event is re-checked
    /// with the predicates that admitted it, the key and occurrence indexes are
    /// rebuilt, and no events are appended.
    ///
    /// # Errors
    /// [`EffectFault::InvalidHistory`] for any event this adapter could not
    /// have committed, and the storage and limit faults.
    #[implements("FSpec-FR-182-AC-9", "FSpec-FR-182-AC-11")]
    #[implements("FSpec-FR-182-AC-4")]
    #[implements("FSpec-FR-835-AC-1")]
    pub fn open_existing(
        root: &Path,
        manifest: EffectAdapterManifest,
        limits: I11Limits,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Self, EffectFault> {
        let limits = limits.effective();
        let mut adapter = Self::empty(root, manifest, limits);
        log::read_log(
            root,
            limits.max_history_events,
            limits.max_document_bytes,
            |name, bytes| -> Result<(), EffectFault> {
                let event: EffectEvent = adapter.decode(&bytes)?;
                // Serde accepts positional arrays for structs such as Pending.entry.
                // Admit only the typed bytes commit could have written and charged.
                if adapter.canonical(&event)? != bytes {
                    return Err(EffectFault::InvalidHistory);
                }
                adapter.check_append(bytes.len())?;
                adapter.validate(&event, Some((bounds, storage)))?;
                adapter.index(&event);
                adapter.events.push(StoredEvent { name, bytes, event });
                Ok(())
            },
        )?;
        Ok(adapter)
    }

    fn empty(root: &Path, manifest: EffectAdapterManifest, limits: I11Limits) -> Self {
        Self {
            manifest,
            root: root.to_owned(),
            limits: limits.effective(),
            events: Vec::new(),
            keys: BTreeMap::new(),
            occurrences: BTreeMap::new(),
            dispatches: 0,
        }
    }

    /// Every committed event and its exact bytes, in commit order.
    pub fn history(&self) -> &[StoredEvent] {
        &self.events
    }

    /// Number of dispatch records, which bounds the transport calls made.
    pub fn transport_calls(&self) -> u64 {
        self.dispatches
    }

    /// Authorize an approved recommendation in the FR-182 order and commit its
    /// pending record, or an identical redelivery as a retry. Every refusal
    /// writes nothing and calls no transport.
    ///
    /// # Errors
    /// [`EffectFault::InvalidInput`] when the approved record is not an FR-822
    /// recommendation or the occurrence is malformed, and the storage and limit faults.
    #[implements(
        "FSpec-FR-182-AC-3",
        "FSpec-FR-182-AC-8",
        "FSpec-FR-182-AC-9",
        "FSpec-FR-835-AC-2",
        "FSpec-FR-329-AC-3"
    )]
    pub fn authorize(
        &mut self,
        recommendation: &Value,
        approval: &Approval,
        grant: &AuthorityGrant,
        now: Instant,
    ) -> Result<Authorization, EffectFault> {
        self.authorize_request(recommendation, approval, grant, now, false)
    }

    /// Authorize a separate compensation occurrence under the same authority
    /// rules as the original request. A retry cannot change its purpose.
    ///
    /// # Errors
    /// As for [Self::authorize].
    #[implements("FSpec-FR-182-AC-13")]
    pub fn authorize_compensation(
        &mut self,
        recommendation: &Value,
        approval: &Approval,
        grant: &AuthorityGrant,
        now: Instant,
    ) -> Result<Authorization, EffectFault> {
        self.authorize_request(recommendation, approval, grant, now, true)
    }

    #[implements("FSpec-FR-182-AC-9", "FSpec-FR-182-AC-13")]
    fn authorize_request(
        &mut self,
        recommendation: &Value,
        approval: &Approval,
        grant: &AuthorityGrant,
        now: Instant,
        compensation: bool,
    ) -> Result<Authorization, EffectFault> {
        let derived = match self.check(recommendation, approval, grant, now)? {
            Ok(derived) => derived,
            Err(refusal) => return Ok(Authorization::Refused(refusal)),
        };
        let occurrence = self.canonical(&approval.occurrence)?;
        if let Some(key) = self.occurrences.get(&occurrence) {
            let state = self.keys.get(key).ok_or(EffectFault::InvalidHistory)?;
            if state.compensation != compensation
                || state.approval != *approval
                || state.grant != *grant
                || state.request != derived.request
                || *key != derived.key
            {
                return Ok(Authorization::Refused(AuthorizationRefusal::KeyConflict));
            }
            let key = key.clone();
            self.commit(EffectEvent::Retry {
                key: key.clone(),
                at: now,
            }, None)?;
            return Ok(Authorization::Admitted { key, retry: true });
        }
        if self.keys.contains_key(&derived.key) {
            return Ok(Authorization::Refused(AuthorizationRefusal::KeyConflict));
        }
        self.commit(EffectEvent::Pending {
            entry: derived.entry,
            compensation,
            key: derived.key.clone(),
            approval: Box::new(approval.clone()),
            grant: Box::new(grant.clone()),
            request: derived.request,
            at: now,
        }, None)?;
        Ok(Authorization::Admitted {
            key: derived.key,
            retry: false,
        })
    }

    /// Send the key's request once. An acknowledged key returns its recorded
    /// outcome with no call. Otherwise the transport-call allowance is checked,
    /// a dispatch record is committed, the same request identity is sent, and
    /// the answer passes acknowledgement intake.
    ///
    /// # Errors
    /// [`EffectFault::Limit`] over the allowance, with nothing written;
    /// [`EffectFault::UnknownKey`]; [`EffectFault::TransportConflict`].
    #[implements("FSpec-FR-182-AC-10", "FSpec-FR-329-AC-1")]
    pub fn dispatch(
        &mut self,
        key: &str,
        transport: &mut dyn EffectTransport,
        now: Instant,
    ) -> Result<DeliveryOutcome, EffectFault> {
        let state = self.keys.get(key).ok_or(EffectFault::UnknownKey)?;
        if state.ack.is_some() {
            return self.outcome(key);
        }
        if now < state.pending_at {
            return Err(EffectFault::InvalidInput);
        }
        if self.dispatches >= self.limits.max_transport_calls {
            return Err(EffectFault::Limit(I11Limit::TransportCalls));
        }
        let request = state.request.clone();
        self.commit(EffectEvent::Dispatching {
            key: key.to_owned(),
            at: now,
        }, None)?;
        match transport.send(&request) {
            Ok(TransportAnswer::Acknowledged(ack)) => self.deliver_ack(key, &ack, now),
            Ok(TransportAnswer::InFlight) | Err(TransportFault) => {
                Ok(DeliveryOutcome::UncertainDelivery)
            }
            Ok(TransportAnswer::ContentConflict) => Err(EffectFault::TransportConflict),
        }
    }

    /// Admit one acknowledgement for a key: the answer to a send or an
    /// external redelivery. Every check runs before any write.
    ///
    /// # Errors
    /// [`EffectFault::UnknownKey`] and the storage and limit faults.
    #[implements("FSpec-FR-182-AC-11", "FSpec-FR-329-AC-2")]
    pub fn deliver_ack(
        &mut self,
        key: &str,
        ack: &TransportAck,
        now: Instant,
    ) -> Result<DeliveryOutcome, EffectFault> {
        let state = self.keys.get(key).ok_or(EffectFault::UnknownKey)?;
        if let Err(refusal) = self.intake(state, ack, now) {
            return Ok(DeliveryOutcome::Refused(refusal));
        }
        let event = match &state.ack {
            Some(admitted) if admitted == ack => EffectEvent::Duplicate {
                key: key.to_owned(),
                ack: ack.clone(),
                at: now,
            },
            Some(_) => return Ok(DeliveryOutcome::Refused(AckRefusal::AckConflict)),
            None => EffectEvent::Received {
                key: key.to_owned(),
                ack: ack.clone(),
                at: now,
            },
        };
        self.commit(event, None)?;
        self.outcome(key)
    }

    /// Reconcile the selected observation documents from a trusted FSL analysis.
    /// No transport is called. Only the first admitted change appends an event.
    ///
    /// # Errors
    /// Unknown key, persistence or document limit failures.
    #[implements("FSpec-FR-182-AC-5", "FSpec-FR-182-AC-12")]
    pub fn observe(
        &mut self,
        key: &str,
        evidence: &ObservationEvidence,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<ObservationOutcome, EffectFault> {
        let state = self.keys.get(key).ok_or(EffectFault::UnknownKey)?;
        if state.observed.is_some() {
            return Ok(ObservationOutcome::AlreadyObserved);
        }
        self.canonical(evidence)?;
        let outcome = self.check_observation(state, evidence, bounds, storage);
        if outcome == ObservationOutcome::Advanced {
            self.commit(EffectEvent::Observed {
                key: key.to_owned(),
                evidence: Box::new(evidence.clone()),
            }, Some((bounds, storage)))?;
        }
        Ok(outcome)
    }

    #[implements("FSpec-FR-182-AC-5", "FSpec-FR-182-AC-12")]
    fn check_observation(
        &self,
        state: &KeyState,
        evidence: &ObservationEvidence,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> ObservationOutcome {
        if state.observed.is_some()
            || state.ack.as_ref().and_then(TransportAck::ack_kind) != Some(AckKind::Accepted)
        {
            return ObservationOutcome::Unobserved;
        }
        evidence.assess(&state.approval, &state.request, &self.manifest, bounds, storage)
    }

    /// The post snapshot eligible to initialize a subsequent workflow run.
    #[implements("FSpec-FR-182-AC-12")]
    pub fn observed_snapshot(&self, key: &str) -> Option<&Value> {
        let index = self.keys.get(key)?.observed?;
        match &self.events.get(index)?.event {
            EffectEvent::Observed { evidence, .. } => Some(&evidence.post),
            _ => None,
        }
    }

    /// Check the exact instance's FSL recovery summary and coverage of
    /// all dispatched compensations in this adapter's durable history.
    ///
    /// # Errors
    /// Unknown key, evidence exceeding the document limit, or
    /// [EffectFault::RecoveryRefused] for an observer or instance mismatch.
    #[implements("FSpec-FR-182-AC-13")]
    pub fn recovered(&self, key: &str, origin: &OriginRecording) -> Result<bool, EffectFault> {
        let state = self.keys.get(key).ok_or(EffectFault::UnknownKey)?;
        self.canonical(origin)?;
        let instance = &state.approval.occurrence.instance;
        let observer = state.approval.recommendation["operation"]
            .as_str()
            .and_then(|operation| self.manifest.entry(operation))
            .ok_or(EffectFault::InvalidHistory)?;
        if !origin
            .recovered(instance, &observer.observer)
            .map_err(EffectFault::RecoveryRefused)?
        {
            return Ok(false);
        }
        for entry in self.keys.values().filter(|entry| {
            entry.compensation
                && entry.first_dispatch.is_some()
                && &entry.approval.occurrence.instance == instance
        }) {
            if !origin.covers_compensation(&entry.approval, &entry.request, &self.manifest) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The key's recorded delivery outcome, with its receipt when accepted.
    ///
    /// # Errors
    /// [`EffectFault::UnknownKey`] and canonical encoding faults.
    pub fn outcome(&self, key: &str) -> Result<DeliveryOutcome, EffectFault> {
        let state = self.keys.get(key).ok_or(EffectFault::UnknownKey)?;
        let Some(ack) = &state.ack else {
            return Ok(DeliveryOutcome::UncertainDelivery);
        };
        match ack.ack_kind() {
            Some(AckKind::Accepted) => Ok(DeliveryOutcome::Delivered(Box::new(
                self.receipt(key, state, ack)?,
            ))),
            Some(AckKind::Rejected) => Ok(DeliveryOutcome::DeliveryRejected(ack.clone())),
            None => Err(EffectFault::InvalidHistory),
        }
    }

    /// Produce the FR-329 receipt in the FR-835 spelling.
    #[implements("FSpec-FR-835-AC-6", "FSpec-FR-182-AC-1")]
    #[implements("FSpec-FR-182-AC-12")]
    fn receipt(
        &self,
        key: &str,
        state: &KeyState,
        ack: &TransportAck,
    ) -> Result<Receipt, EffectFault> {
        let approval = &state.approval;
        let grant = &state.grant;
        let receipt = EffectDecisionReceipt {
            contract_version: RECEIPT_VERSION.to_owned(),
            decision: approval.recommendation.clone(),
            authority_grant: GrantRecord {
                actor: grant.actor.clone(),
                action: grant.action.clone(),
                subject: grant.subject.clone(),
                scope: grant.scope.clone(),
                rights: grant.rights.clone(),
                issued: grant.issued,
                expiry: grant.expiry,
                approval: ApprovalRecord {
                    actor: approval.actor.clone(),
                    decided: approval.decided,
                    occurrence: approval.occurrence.clone(),
                },
            },
            idempotency_key: key.to_owned(),
            effect_request: state.request.clone(),
            transport_receipt: ack.clone(),
            effect_observation: self
                .observed_snapshot(key)
                .map(|post| serde_json::from_value(post["identity"].clone()))
                .transpose()?,
            lineage: Lineage {
                retries: state.retries.clone(),
                duplicates: state.duplicates.clone(),
                ..Lineage::default()
            },
        };
        let bytes = self.canonical(&receipt)?;
        Ok(Receipt { receipt, bytes })
    }

    /// The FR-182 checks in order. `Err` is an operational fault; the inner
    /// `Err` is the refusal.
    #[implements("FSpec-FR-182-AC-8", "FSpec-FR-182-AC-9", "FSpec-FR-835-AC-2")]
    fn check(
        &self,
        recommendation: &Value,
        approval: &Approval,
        grant: &AuthorityGrant,
        now: Instant,
    ) -> Result<Result<Derived, AuthorizationRefusal>, EffectFault> {
        if self.canonical(recommendation)? != self.canonical(&approval.recommendation)? {
            return Ok(Err(AuthorizationRefusal::ApprovalMismatch));
        }
        if !approval.occurrence.well_formed() {
            return Err(EffectFault::InvalidInput);
        }
        let record = Recommendation::read(recommendation, self.limits.max_document_bytes)
            .ok_or(EffectFault::InvalidInput)?;
        let Some(entry) = self.manifest.entry(record.operation) else {
            return Ok(Err(AuthorizationRefusal::OperationNotInManifest));
        };
        if !entry.approvers.contains(&approval.actor) {
            return Ok(Err(AuthorizationRefusal::UnapprovedActor));
        }
        if grant.actor != approval.actor
            || grant.action != entry.effect
            || self.canonical(&grant.subject)? != self.canonical(record.receiver)?
        {
            return Ok(Err(AuthorizationRefusal::AuthorityMismatch));
        }
        if grant.scope != entry.scope {
            return Ok(Err(AuthorizationRefusal::ScopeMismatch));
        }
        if !entry
            .rights
            .iter()
            .all(|right| grant.rights.contains(right))
        {
            return Ok(Err(AuthorizationRefusal::RightsMissing));
        }
        if !(grant.issued <= approval.decided && approval.decided <= now && now < grant.expiry) {
            return Ok(Err(AuthorizationRefusal::Expired));
        }
        let tuple = serde_json::json!([self.manifest.adapter(), approval.occurrence, entry.effect]);
        let key =
            String::from_utf8(self.canonical(&tuple)?).map_err(|_| EffectFault::Noncanonical)?;
        Ok(Ok(Derived {
            entry: Box::new(entry.clone()),
            request: EffectRequest {
                adapter: self.manifest.adapter().to_owned(),
                operation: entry.effect.clone(),
                arguments: record.arguments.clone(),
                identity: key.clone(),
            },
            key,
        }))
    }

    /// The intake predicates shared by live intake and reopen.
    #[implements("FSpec-FR-182-AC-11", "FSpec-FR-182-AC-14")]
    fn intake(&self, state: &KeyState, ack: &TransportAck, at: Instant) -> Result<(), AckRefusal> {
        if ack.ack_kind().is_none() {
            return Err(AckRefusal::UnknownKind);
        }
        if ack.identity.is_empty() {
            return Err(AckRefusal::EmptyIdentity);
        }
        if ack.request != state.request.identity || ack.adapter != self.manifest.adapter() {
            return Err(AckRefusal::ReceiptMismatch);
        }
        let Some(first) = state.first_dispatch else {
            return Err(AckRefusal::NotDispatched);
        };
        if ack.time < first {
            return Err(AckRefusal::StaleReceipt);
        }
        if ack.time > at {
            return Err(AckRefusal::ReceiptMismatch);
        }
        Ok(())
    }

    /// Whether this adapter could have committed `event` after the current
    /// history.
    #[implements("FSpec-FR-182-AC-12")]
    #[implements("FSpec-FR-182-AC-3", "FSpec-FR-182-AC-13")]
    fn validate(
        &self,
        event: &EffectEvent,
        owner: Option<(&Bounds, &StorageBudget)>,
    ) -> Result<(), EffectFault> {
        let state = self.keys.get(event.key());
        let valid = match (event, state) {
            (
                EffectEvent::Pending {
                    entry,
                    key,
                    approval,
                    grant,
                    request,
                    at,
                    ..
                },
                None,
            ) => match self.check(&approval.recommendation, approval, grant, *at) {
                Ok(Ok(derived)) => {
                    derived.key == *key
                        && derived.entry == *entry
                        && derived.request == *request
                        && !self
                            .occurrences
                            .contains_key(&self.canonical(&approval.occurrence)?)
                }
                Ok(Err(_)) | Err(EffectFault::InvalidInput) => false,
                Err(fault) => return Err(fault),
            },
            (EffectEvent::Observed { evidence, .. }, Some(state)) => {
                let Some((bounds, storage)) = owner else {
                    return Err(EffectFault::InvalidHistory);
                };
                match self.check_observation(state, evidence, bounds, storage) {
                    ObservationOutcome::Advanced => true,
                    ObservationOutcome::Stopped(stop) => return Err(EffectFault::Stop(stop)),
                    _ => false,
                }
            }
            (EffectEvent::Retry { at, .. }, Some(state)) => {
                state.approval.decided <= *at && *at < state.grant.expiry
            }
            (EffectEvent::Dispatching { at, .. }, Some(state)) => {
                state.ack.is_none()
                    && state.pending_at <= *at
                    && self.dispatches < self.limits.max_transport_calls
            }
            (EffectEvent::Received { ack, at, .. }, Some(state)) => {
                state.ack.is_none() && self.intake(state, ack, *at).is_ok()
            }
            (EffectEvent::Duplicate { ack, at, .. }, Some(state)) => {
                state.ack.as_ref() == Some(ack) && self.intake(state, ack, *at).is_ok()
            }
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            Err(EffectFault::InvalidHistory)
        }
    }

    /// Apply a validated event to the in-memory indexes.
    #[implements("FSpec-FR-182-AC-12", "FSpec-FR-182-AC-13")]
    fn index(&mut self, event: &EffectEvent) {
        match event {
            EffectEvent::Pending {
                compensation,
                key,
                approval,
                grant,
                request,
                at,
                ..
            } => {
                if let Ok(occurrence) = self.canonical(&approval.occurrence) {
                    self.occurrences.insert(occurrence, key.clone());
                }
                self.keys.insert(
                    key.clone(),
                    KeyState {
                        compensation: *compensation,
                        observed: None,
                        approval: (**approval).clone(),
                        grant: (**grant).clone(),
                        request: request.clone(),
                        pending_at: *at,
                        retries: Vec::new(),
                        first_dispatch: None,
                        ack: None,
                        duplicates: Vec::new(),
                    },
                );
            }
            EffectEvent::Observed { key, .. } => {
                if let Some(state) = self.keys.get_mut(key) {
                    state.observed = Some(self.events.len());
                }
            }
            EffectEvent::Retry { key, at } => {
                if let Some(state) = self.keys.get_mut(key) {
                    state.retries.push(*at);
                }
            }
            EffectEvent::Dispatching { key, at } => {
                self.dispatches += 1;
                if let Some(state) = self.keys.get_mut(key) {
                    state.first_dispatch =
                        Some(state.first_dispatch.map_or(*at, |first| first.min(*at)));
                }
            }
            EffectEvent::Received { key, ack, .. } => {
                if let Some(state) = self.keys.get_mut(key) {
                    state.ack = Some(ack.clone());
                }
            }
            EffectEvent::Duplicate { key, ack, .. } => {
                if let Some(state) = self.keys.get_mut(key) {
                    state.duplicates.push(ack.identity.clone());
                }
            }
        }
    }

    fn commit(
        &mut self,
        event: EffectEvent,
        owner: Option<(&Bounds, &StorageBudget)>,
    ) -> Result<(), EffectFault> {
        let bytes = self.canonical(&event)?;
        self.check_append(bytes.len())?;
        self.validate(&event, owner)?;
        let index = self.events.len();
        let mut committed = None;
        let result = log::commit_event(&self.root, index, &bytes, |name| committed = Some(name));
        if let Some(name) = committed {
            self.index(&event);
            self.events.push(StoredEvent { name, bytes, event });
        }
        Ok(result?)
    }

    fn check_append(&self, bytes: usize) -> Result<(), EffectFault> {
        let bytes =
            u64::try_from(bytes).map_err(|_| EffectFault::Limit(I11Limit::DocumentBytes))?;
        if bytes > self.limits.max_document_bytes {
            return Err(EffectFault::Limit(I11Limit::DocumentBytes));
        }
        let mut total = bytes;
        for event in &self.events {
            let size = u64::try_from(event.bytes.len())
                .map_err(|_| EffectFault::Limit(I11Limit::HistoryBytes))?;
            total = total
                .checked_add(size)
                .ok_or(EffectFault::Limit(I11Limit::HistoryBytes))?;
        }
        if total > self.limits.max_history_bytes {
            return Err(EffectFault::Limit(I11Limit::HistoryBytes));
        }
        let events = u64::try_from(self.events.len())
            .map_err(|_| EffectFault::Limit(I11Limit::HistoryEvents))?;
        if events >= self.limits.max_history_events {
            return Err(EffectFault::Limit(I11Limit::HistoryEvents));
        }
        Ok(())
    }

    fn canonical<T: Serialize>(&self, value: &T) -> Result<Vec<u8>, EffectFault> {
        let value = serde_json::to_value(value)?;
        Ok(filament_canonical::to_vec(
            &value,
            filament_canonical::Limits::new(self.limits.max_document_bytes),
        )?)
    }

    fn decode<T: serde::de::DeserializeOwned>(&self, bytes: &[u8]) -> Result<T, EffectFault> {
        let max = self.limits.max_document_bytes;
        let document = filament_canonical::read(bytes, max)?;
        if filament_canonical::to_vec(&document, filament_canonical::Limits::new(max))? != bytes {
            return Err(EffectFault::Noncanonical);
        }
        Ok(serde_json::from_slice(bytes)?)
    }
}

/// The members of an FR-822 record the adapter reads; the record itself stays
/// FSL's opaque document.
struct Recommendation<'a> {
    operation: &'a str,
    receiver: &'a Value,
    arguments: &'a Value,
}

impl<'a> Recommendation<'a> {
    #[implements("FSpec-FR-182-AC-3")]
    fn read(record: &'a Value, max_bytes: u64) -> Option<Self> {
        let instance = record.get("instance")?.as_str()?;
        let actor = record.get("actor");
        if record.as_object()?.len() != 7 + usize::from(actor.is_some())
            || record.get("type")?.as_str()? != "protocol-recommendation"
            || record.get("node")?.as_str()?.split('/').any(str::is_empty)
            || record.get("role")?.as_str()?.is_empty()
            || instance.parse::<u64>().ok()?.to_string() != instance
        {
            return None;
        }
        let operation = record.get("operation")?.as_str()?;
        let receiver = record.get("receiver")?;
        let arguments = record.get("arguments").filter(|value| value.is_array())?;
        // FSL owns the FR-181 reference and argument grammar. Read the
        // application shape only, without evaluating or executing it.
        for subject in std::iter::once(receiver).chain(actor) {
            if subject["type"] != "reference" || subject["identity"].as_str()?.is_empty() {
                return None;
            }
            let transition = serde_json::json!({
                "type":"transition", "operation":operation,
                "receiver":subject,"arguments":arguments
            });
            fsl_replay::shared_wire::TransitionIdentity::read_within(
                &transition,
                filament_canonical::Limits::new(max_bytes),
                true,
            )
            .ok()?;
        }
        Some(Self {
            operation,
            receiver,
            arguments,
        })
    }
}
