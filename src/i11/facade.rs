// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Original descriptor preparation and real native execution through Runtime's port.
//!
//! The closed descriptor has `producer`, `original_constructor_facts` and `steps`. Each step selects exactly
//! one of `authorize_reconcile`, `persist_pending_and_drop`, `reopen_and_reconcile`
//! and supplies its `inputs`: manifest, decision, authority_grant, idempotency_key,
//! effect_request, transport_receipt and now_ns file references. Preparation is
//! bounded to sixteen steps and exposes every read before Runtime staging.
//! Producer is the raw static-bundle proposal. Descriptors and constructor facts
//! are strict JSON source documents; decision, grant, request, key and receipt
//! inputs are canonical owner documents. Manifest and clock are explicit text. No selected
//! file contains further filesystem references consumed by this implementation.
//!
//! The native serialized observation owns `original_descriptor`, `attempts`, `steps` and
//! `business_evidence`. Each step is externally tagged `reconciled`, `refused` or
//! `pending_dropped`. A reconciled step contains the complete typed FR-329 receipt,
//! exact canonical receipt bytes and full actual history; refusal contains its
//! native reason and actual history. History contains every ordered committed
//! document with its exact bytes, configured/effective limits and measured usage.
//! Business evidence serializes all complete-v1 native payloads, canonical
//! component/bundle/lineage/query bytes, actual owner usage and all native limits.
//! These are the isolated fixture owner's observations, not a universal I11 wire
//! format or a Runtime-selected diagnostic projection.

use std::path::{Component, Path};
use std::sync::Arc;

use filament_observation::authority::{self, query};
use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
use fsl_replay::Cancel;
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::observation::{qualify_refund, OriginalConstructorFacts, RefundEvidence};
use super::{
    decode, AuthorizedRequest, I11Attempt, I11Fault, I11HistorySnapshot, I11HistoryStore,
    I11Limits, I11Refusal, I11Success,
};
use crate::effect::store::read_bounded;

/// Explicit closed-fixture references; every read is known before staging.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptReferences {
    manifest: String,
    decision: String,
    authority_grant: String,
    idempotency_key: String,
    effect_request: String,
    transport_receipt: String,
    now_ns: String,
}

impl AttemptReferences {
    fn references(&self) -> [&str; 7] {
        [
            &self.manifest,
            &self.decision,
            &self.authority_grant,
            &self.idempotency_key,
            &self.effect_request,
            &self.transport_receipt,
            &self.now_ns,
        ]
    }
}

/// These operations exercise actual store boundaries rather than simulating a crash.
#[derive(Debug, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    AuthorizeReconcile { inputs: AttemptReferences },
    PersistPendingAndDrop { inputs: AttemptReferences },
    ReopenAndReconcile { inputs: AttemptReferences },
}

impl Step {
    fn inputs(&self) -> &AttemptReferences {
        match self {
            Self::AuthorizeReconcile { inputs }
            | Self::PersistPendingAndDrop { inputs }
            | Self::ReopenAndReconcile { inputs } => inputs,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    steps: Vec<Step>,
    producer: String,
    original_constructor_facts: String,
}

/// Original preparation with its finite input closure and supplied descriptor.
pub struct PreparedI11Input {
    original: Vec<u8>,
    descriptor: Descriptor,
    references: Vec<String>,
}

/// Preparation failures retain their native operational/intake cause.
#[derive(Debug, thiserror::Error)]
pub enum I11InputError {
    /// Native bounded original decoding failed before any I/O or effect.
    #[error("{0}")]
    Decode(#[from] I11Fault),
    /// The explicit operation sequence cannot execute against one owned store.
    #[error("I11 invalid operation schedule")]
    Schedule,
}

/// No fallback projection exists for unavailable complete native observations.
#[derive(Debug, thiserror::Error)]
#[error("I11 complete native observation unavailable")]
pub struct I11ProjectionError;

/// Real isolated caller configured exclusively with native resource bounds.
pub struct IsolatedI11Facade {
    limits: I11Limits,
    observation_limits: authority::Limits,
    query_limits: query::Limits,
}

impl IsolatedI11Facade {
    /// Construct the actual caller; there is no default or absent-caller adapter.
    pub fn new(
        limits: I11Limits,
        observation_limits: authority::Limits,
        query_limits: query::Limits,
    ) -> Self {
        Self {
            limits,
            observation_limits,
            query_limits,
        }
    }

    #[implements("FSpec-FR-182-AC-1", "FSpec-FR-182-AC-3")]
    fn authorize_pending_in(
        &self,
        store: &mut I11HistoryStore,
        attempt: &I11Attempt,
        cancel: &Cancel,
    ) -> Result<Result<AuthorizedRequest, I11Refusal>, I11Fault> {
        check_cancel(cancel)?;
        store.authorize_pending(attempt)
    }

    #[implements("FSpec-FR-182-AC-1", "FSpec-FR-182-AC-2", "FSpec-FR-182-AC-4")]
    fn reconcile_in(
        &self,
        store: &mut I11HistoryStore,
        authorized: AuthorizedRequest,
        cancel: &Cancel,
    ) -> Result<I11Success, I11Fault> {
        check_cancel(cancel)?;
        store.reconcile(authorized)
    }

    fn attempt(
        &self,
        input: &AttemptReferences,
        root: &Path,
        cancel: &Cancel,
    ) -> Result<I11Attempt, I11Fault> {
        let read = |reference: &str| {
            check_cancel(cancel)?;
            read_input(root, reference, self.limits.effective().max_document_bytes)
        };
        let limits = self.limits.effective();
        let manifest = String::from_utf8(read(&input.manifest)?).map_err(|_| I11Fault::Manifest)?;
        let now = String::from_utf8(read(&input.now_ns)?).map_err(|_| I11Fault::InvalidInput)?;
        let key: Vec<String> = decode(&read(&input.idempotency_key)?, limits)?;
        if key.len() != 3 {
            return Err(I11Fault::InputReference);
        }
        let key_bytes = super::canonical(&key, limits)?;
        let idempotency_key = String::from_utf8(key_bytes).map_err(|_| I11Fault::InvalidInput)?;
        Ok(I11Attempt {
            manifest: manifest.trim_end_matches('\n').to_owned(),
            decision: decode(&read(&input.decision)?, limits)?,
            authority_grant: decode(&read(&input.authority_grant)?, limits)?,
            idempotency_key,
            effect_request: decode(&read(&input.effect_request)?, limits)?,
            transport_receipt: decode(&read(&input.transport_receipt)?, limits)?,
            now_ns: now.trim_end_matches('\n').to_owned(),
        })
    }
}

/// Actual native results in execution order, including the durable drop boundary.
pub enum I11StepResult {
    /// Typed successful execution and actual attributed receipt/history.
    Reconciled(Box<I11Success>),
    /// Typed policy refusal and actual history before any forbidden dispatch.
    Refused(Box<I11Refusal>),
    /// Actual durable snapshot before dropping the caller and store.
    PendingDropped(I11HistorySnapshot),
}

struct Invocation {
    original: Vec<u8>,
    attempts: Vec<I11Attempt>,
    steps: Vec<I11StepResult>,
    evidence: RefundEvidence,
}

/// An operational failure retains acquired evidence and actual partial history.
/// It is never serialized as a semantic policy refusal.
pub struct I11ExecutionFault {
    cause: Box<I11Fault>,
    original: Vec<u8>,
    attempts: Vec<I11Attempt>,
    completed: Vec<I11StepResult>,
    evidence: RefundEvidence,
    history: Option<Result<I11HistorySnapshot, Box<I11Fault>>>,
}

impl I11ExecutionFault {
    /// Original typed operational cause; no text matching or policy conversion.
    pub fn cause(&self) -> &I11Fault {
        &self.cause
    }
    /// Complete native business evidence acquired before execution failed.
    pub fn evidence(&self) -> &RefundEvidence {
        &self.evidence
    }
    /// Actual snapshot attempt at failure, including a native snapshot failure.
    pub fn history(&self) -> Option<Result<&I11HistorySnapshot, &I11Fault>> {
        self.history
            .as_ref()
            .map(|snapshot| snapshot.as_ref().map_err(|error| &**error))
    }
    /// Number of completed actual native operations retained by this failure.
    pub fn completed_steps(&self) -> usize {
        self.completed.len()
    }
    /// Every original typed completed result, with its complete retained history.
    pub fn steps(&self) -> &[I11StepResult] {
        &self.completed
    }
    /// Original descriptor bytes, before preparation or any input admission.
    pub fn original(&self) -> &[u8] {
        &self.original
    }
    /// All actual decoded supplied attempts, including the one that faulted.
    pub fn attempts(&self) -> &[I11Attempt] {
        &self.attempts
    }
}

impl std::fmt::Display for I11ExecutionFault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.cause, formatter)
    }
}

impl std::fmt::Debug for I11ExecutionFault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("I11ExecutionFault")
            .field("cause", &self.cause)
            .field("completed_steps", &self.completed.len())
            .field("history", &self.history)
            .finish_non_exhaustive()
    }
}

/// Original native success retains all steps and real QObs capabilities.
pub struct I11InvocationSuccess {
    invocation: Arc<Invocation>,
}

/// Original native refusal retains prior real execution and actual refusal.
pub struct I11InvocationRefusal {
    invocation: Arc<Invocation>,
}

/// Complete native owner observation sharing the original native capabilities.
/// Serializing this value cannot drop query, lineage or any authority view.
pub struct I11Observation {
    invocation: Arc<Invocation>,
}

macro_rules! native_accessors {
    ($owner:ident) => {
        impl $owner {
            /// Complete original native operation results, in actual execution order.
            pub fn steps(&self) -> &[I11StepResult] {
                &self.invocation.steps
            }
            /// The same retained native history/selection/views/query capability set.
            pub fn evidence(&self) -> &RefundEvidence {
                &self.invocation.evidence
            }
            /// Actual typed original supplied inputs, including refused mutations.
            pub fn attempts(&self) -> &[I11Attempt] {
                &self.invocation.attempts
            }
        }
    };
}

native_accessors!(I11InvocationSuccess);
native_accessors!(I11InvocationRefusal);
native_accessors!(I11Observation);

impl NativeI11Caller for IsolatedI11Facade {
    type PreparedInput = PreparedI11Input;
    type InputError = I11InputError;
    type Success = I11InvocationSuccess;
    type Refusal = I11InvocationRefusal;
    type Fault = I11Fault;
    type Observation = I11Observation;
    type ProjectionError = I11ProjectionError;

    #[implements("FSL-FR-1061-AC-6")]
    fn prepare(&self, original: &[u8], cancel: &Cancel) -> Result<PreparedI11Input, I11InputError> {
        check_cancel(cancel)?;
        let descriptor: Descriptor = decode_source(original, self.limits.effective())?;
        if descriptor.steps.is_empty() || descriptor.steps.len() > 16 {
            return Err(I11InputError::Schedule);
        }
        let mut dropped = false;
        for step in &descriptor.steps {
            match step {
                Step::PersistPendingAndDrop { .. } if !dropped => dropped = true,
                Step::ReopenAndReconcile { .. } if dropped => dropped = false,
                Step::AuthorizeReconcile { .. } if !dropped => {}
                _ => return Err(I11InputError::Schedule),
            }
        }
        if dropped {
            return Err(I11InputError::Schedule);
        }
        let mut references = Vec::new();
        for path in descriptor
            .steps
            .iter()
            .flat_map(|step| step.inputs().references())
            .chain([
                descriptor.producer.as_str(),
                descriptor.original_constructor_facts.as_str(),
            ])
        {
            validate_reference(path)?;
            if !references.iter().any(|existing| existing == path) {
                references.push(path.to_owned());
            }
        }
        check_cancel(cancel)?;
        Ok(PreparedI11Input {
            original: original.to_vec(),
            descriptor,
            references,
        })
    }

    fn references<'a>(&self, input: &'a PreparedI11Input) -> &'a [String] {
        &input.references
    }

    #[implements(
        "FSpec-FR-182-AC-1",
        "FSpec-FR-182-AC-2",
        "FSpec-FR-182-AC-3",
        "FSpec-FR-182-AC-4",
        "FSpec-FR-182-AC-5"
    )]
    fn invoke(
        &self,
        input: &PreparedI11Input,
        admitted_input_root: &Path,
        owned_history_root: &Path,
        cancel: &Cancel,
    ) -> Result<Result<I11InvocationSuccess, I11InvocationRefusal>, I11Fault> {
        check_cancel(cancel)?;
        let input_root = admitted_input_root.canonicalize()?;
        let history_root = owned_history_root.canonicalize()?;
        if input_root.starts_with(&history_root) || history_root.starts_with(&input_root) {
            return Err(I11Fault::InputReference);
        }
        let producer = read_input(
            &input_root,
            &input.descriptor.producer,
            self.limits.effective().max_document_bytes,
        )?;
        let facts = read_input(
            &input_root,
            &input.descriptor.original_constructor_facts,
            self.limits.effective().max_document_bytes,
        )?;
        let original_constructor_facts: OriginalConstructorFacts =
            decode_source(&facts, self.limits.effective())?;
        let attempts = input
            .descriptor
            .steps
            .iter()
            .map(|step| self.attempt(step.inputs(), &input_root, cancel))
            .collect::<Result<Vec<_>, _>>()?;
        let evidence = qualify_refund(
            &producer,
            original_constructor_facts,
            self.observation_limits,
            self.query_limits,
        )?;
        // All supplied files and independent business evidence are admitted before
        // creating pending state. The existing Runtime stager owns the closure.
        let mut store = None;
        let mut caller = Some(Self::new(
            self.limits,
            self.observation_limits,
            self.query_limits,
        ));
        let mut steps = Vec::new();
        let execution = (|| -> Result<(), I11Fault> {
            store = Some(I11HistoryStore::create_in(&history_root, self.limits)?);
            for (step, attempt) in input.descriptor.steps.iter().zip(&attempts) {
                check_cancel(cancel)?;
                if matches!(step, Step::ReopenAndReconcile { .. }) {
                    if store.is_some() {
                        return Err(I11Fault::InvalidHistory);
                    }
                    if caller.is_some() {
                        return Err(I11Fault::InvalidHistory);
                    }
                    caller = Some(Self::new(
                        self.limits,
                        self.observation_limits,
                        self.query_limits,
                    ));
                    let reopened_caller = caller.as_ref().ok_or(I11Fault::InvalidHistory)?;
                    store = Some(I11HistoryStore::open_existing(
                        &history_root,
                        reopened_caller.limits,
                    )?);
                }
                let active = store.as_mut().ok_or(I11Fault::InvalidHistory)?;
                let active_caller = caller.as_ref().ok_or(I11Fault::InvalidHistory)?;
                let authorized =
                    match active_caller.authorize_pending_in(active, attempt, cancel)? {
                        Ok(authorized) => authorized,
                        Err(refusal) => {
                            steps.push(I11StepResult::Refused(Box::new(refusal)));
                            break;
                        }
                    };
                if matches!(step, Step::PersistPendingAndDrop { .. }) {
                    let snapshot = active.snapshot()?;
                    drop(authorized);
                    drop(store.take());
                    caller = None;
                    steps.push(I11StepResult::PendingDropped(snapshot));
                } else {
                    check_cancel(cancel)?;
                    let success = active_caller.reconcile_in(active, authorized, cancel)?;
                    steps.push(I11StepResult::Reconciled(Box::new(success)));
                }
            }
            Ok(())
        })();
        if let Err(cause) = execution {
            let history = store
                .as_ref()
                .map(|store| store.snapshot().map_err(Box::new));
            return Err(I11Fault::Execution(Box::new(I11ExecutionFault {
                cause: Box::new(cause),
                original: input.original.clone(),
                attempts,
                completed: steps,
                evidence,
                history,
            })));
        }
        let refused = matches!(steps.last(), Some(I11StepResult::Refused(_)));
        let invocation = Arc::new(Invocation {
            original: input.original.clone(),
            attempts,
            steps,
            evidence,
        });
        if refused {
            Ok(Err(I11InvocationRefusal { invocation }))
        } else {
            Ok(Ok(I11InvocationSuccess { invocation }))
        }
    }

    fn observation(
        &self,
        result: &Result<I11InvocationSuccess, I11InvocationRefusal>,
    ) -> Result<I11Observation, I11ProjectionError> {
        let invocation = match result {
            Ok(success) => &success.invocation,
            Err(refusal) => &refusal.invocation,
        };
        Ok(I11Observation {
            invocation: Arc::clone(invocation),
        })
    }
}

impl Serialize for I11Observation {
    #[implements("FSL-FR-1061-AC-5")]
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("I11Observation", 4)?;
        state.serialize_field("original_descriptor", &self.invocation.original)?;
        state.serialize_field("attempts", &self.invocation.attempts)?;
        state.serialize_field("steps", &self.invocation.steps)?;
        state.serialize_field("business_evidence", &self.invocation.evidence)?;
        state.end()
    }
}

impl Serialize for I11StepResult {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Reconciled(success) => {
                serializer.serialize_newtype_variant("I11Step", 0, "reconciled", success)
            }
            Self::Refused(refusal) => {
                serializer.serialize_newtype_variant("I11Step", 1, "refused", refusal)
            }
            Self::PendingDropped(snapshot) => {
                serializer.serialize_newtype_variant("I11Step", 2, "pending_dropped", snapshot)
            }
        }
    }
}

fn decode_source<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    limits: I11Limits,
) -> Result<T, I11Fault> {
    let _document = filament_canonical::read(bytes, limits.effective().max_document_bytes)?;
    Ok(serde_json::from_slice(bytes)?)
}

fn check_cancel(cancel: &Cancel) -> Result<(), I11Fault> {
    if cancel.poll() {
        Err(I11Fault::Cancelled)
    } else {
        Ok(())
    }
}

#[implements("FSL-FR-1061-AC-6")]
fn validate_reference(reference: &str) -> Result<(), I11Fault> {
    let path = Path::new(reference);
    if reference.is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(I11Fault::InputReference);
    }
    Ok(())
}

fn read_input(root: &Path, reference: &str, limit: u64) -> Result<Vec<u8>, I11Fault> {
    validate_reference(reference)?;
    let mut selected = root.to_owned();
    for component in Path::new(reference).components() {
        selected.push(component);
        if std::fs::symlink_metadata(&selected)?
            .file_type()
            .is_symlink()
        {
            return Err(I11Fault::InputReference);
        }
    }
    Ok(read_bounded(&selected, limit)?)
}
