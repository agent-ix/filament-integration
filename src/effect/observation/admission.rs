// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Reconcile the documents selected in one FSL origin assessment with the
//! approved request. FSL owns lifecycle matching and recovery classification.

use std::collections::BTreeMap;

use filament_exact::{Bounds, Stop, StorageBudget};
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{assessed_root, receiver_fields};
use crate::effect::{
    Approval, DocumentReference, EffectAdapterManifest, EffectRequest, WorkflowInstance,
};

/// The original recording and the corresponding item from the trusted FSL
/// result. Supply both from the same analysis, never from a transport reply.
/// The wire reader validates shape only. The analysis caller owns provenance.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OriginRecording {
    /// Selected FR-737 recording.
    pub recording: Value,
    /// FSL's FR-059 item, including its request and instance summaries.
    pub item: Value,
}

/// Observer documents selected for the assessed origin and its admitted model.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationEvidence {
    /// The native assessment and the recording it assessed.
    pub origin: OriginRecording,
    /// The semantic-IR model used to resolve declarations and parameter order.
    pub model: Value,
    /// The observer's invocation for the request.
    pub invocation: Value,
    /// The selected pre snapshot.
    pub pre: Value,
    /// The selected post snapshot.
    pub post: Value,
}

/// Result of an observation submission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationOutcome {
    /// A newly admitted change is durable.
    Advanced,
    /// The occurrence already advanced. No second event was written.
    AlreadyObserved,
    /// Delivery, lifecycle or successful attempt evidence is missing.
    Unobserved,
    /// A supplied document conflicts with the request or native application.
    Refused(ObservationRefusal),
    /// The caller's request bounds or storage owner stopped this assessment.
    Stopped(Stop),
}

/// Why the supplied observation cannot establish this effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationRefusal {
    /// The recording or selected observation came from another authority.
    ObservationAuthorityMismatch,
    /// The decision, request, application or receiver differs.
    ObservationSubjectMismatch,
    /// The workflow instance differs from the approval.
    InstanceMismatch,
    /// The receiver did not change.
    NoDomainChange,
    /// The snapshots disagree with the native change.
    DomainChangeMismatch,
    /// A state key or a selected field could not be resolved uniquely.
    ObservationProjectionInvalid,
}

#[derive(Debug)]
enum AssessmentError {
    Refused(ObservationRefusal),
    Stopped(Stop),
}

impl From<ObservationRefusal> for AssessmentError {
    fn from(value: ObservationRefusal) -> Self {
        Self::Refused(value)
    }
}

use ObservationRefusal::{
    DomainChangeMismatch, InstanceMismatch, NoDomainChange, ObservationAuthorityMismatch,
    ObservationProjectionInvalid, ObservationSubjectMismatch,
};

fn unique<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

fn index(value: &Value) -> Option<usize> {
    usize::try_from(value.as_u64()?).ok()
}

#[implements("FSpec-FR-182-AC-12", "FSpec-FR-182-AC-13")]
fn same_application(step: &Value, approved: &Value) -> bool {
    ["operation", "receiver", "arguments"]
        .iter()
        .all(|name| step.get(*name).is_some() && step.get(*name) == approved.get(*name))
}

impl OriginRecording {
    #[implements("FSpec-FR-182-AC-12", "FSpec-FR-182-AC-13")]
    fn settled(&self, instance: &WorkflowInstance) -> Option<&str> {
        let recording = &self.recording;
        let request = &self.item["request"];
        let selected = json!(instance);
        if recording["format"] != "filament.protocol-recording/1"
            || recording["execution_instance"] != selected
            || request["execution_instance"] != selected
            || request["recording"] != recording["identity"]
            || self.item["recording"] != recording["identity"]
            || self.item["record"]["result"] != self.item["global"]["label"]
            || !matches!(
                self.item["global"]["label"].as_str(),
                Some("proved" | "inconclusive" | "refuted")
            )
            || fsl_replay::read_recording_result_entry(&self.item).is_err()
        {
            return None;
        }
        let lifecycle = &recording["lifecycle"];
        if index(&lifecycle["horizon"]["observations"])?
            != recording["observations"].as_array()?.len()
            || index(&lifecycle["horizon"]["checkpoint"])? != lifecycle["prefix"].as_array()?.len()
        {
            return None;
        }
        let summaries = self.item["instance_recovery"].as_array()?;
        unique(
            summaries
                .iter()
                .filter(|summary| summary["instance"] == selected),
        )?["outcome"]
            .as_str()
    }

    /// Locate exactly one observation with its unique native binding. The
    /// observation and transition positions are independent indexes.
    #[implements("FSpec-FR-182-AC-12", "FSpec-FR-182-AC-13")]
    fn bound(&self, kind: &str, matches: impl Fn(&Value) -> bool) -> Option<(usize, &Value)> {
        let rows = self.recording["observations"].as_array()?;
        let (position, row) = unique(
            rows.iter()
                .enumerate()
                .filter(|(_, row)| row["kind"] == kind && matches(row)),
        )?;
        if row
            .get("instance")
            .is_some_and(|key| key != &self.recording["execution_instance"])
        {
            return None;
        }
        let lifecycle = &self.recording["lifecycle"];
        let bindings = lifecycle["bindings"].as_array()?;
        let binding = unique(
            bindings
                .iter()
                .filter(|entry| index(&entry["observation"]) == Some(position)),
        )?;
        let transition = index(&binding["transition"])?;
        lifecycle["prefix"].as_array()?.get(transition)?;
        Some((transition, row))
    }

    #[implements("FSpec-FR-182-AC-13")]
    pub(crate) fn recovered(
        &self,
        instance: &WorkflowInstance,
        observer: &str,
    ) -> Result<bool, ObservationRefusal> {
        let selected = &self.item["request"];
        if self.recording["identity"]["authority"] != observer
            || selected["recording"]["authority"] != observer
            || selected["assessed_root"]["observation"]["authority"] != observer
        {
            return Err(ObservationAuthorityMismatch);
        }
        if selected["execution_instance"] != json!(instance)
            || self.recording["execution_instance"] != json!(instance)
        {
            return Err(InstanceMismatch);
        }
        Ok(self.settled(instance) == Some("recovered"))
    }

    #[implements("FSpec-FR-182-AC-13")]
    pub(crate) fn covers_compensation(
        &self,
        approval: &Approval,
        request: &EffectRequest,
        manifest: &EffectAdapterManifest,
    ) -> bool {
        let decision = &approval.recommendation;
        let Some(entry) = decision["operation"]
            .as_str()
            .and_then(|op| manifest.entry(op))
        else {
            return false;
        };
        if self.recording["identity"]["authority"] != entry.observer {
            return false;
        }
        let Some((i, _)) = self.bound("compensation-attempt", |row| {
            row["keys"]["compensation_attempt"] == request.identity
        }) else {
            return false;
        };
        let step = &self.recording["lifecycle"]["prefix"][i]["transition"];
        step["step"] == "cattempt" && same_application(step, decision)
    }
}

impl ObservationEvidence {
    #[implements("FSpec-FR-182-AC-5", "FSpec-FR-182-AC-12")]
    pub(crate) fn assess(
        &self,
        approval: &Approval,
        request: &EffectRequest,
        manifest: &EffectAdapterManifest,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> ObservationOutcome {
        match self.check(approval, request, manifest, bounds, storage) {
            Ok(Some(())) => ObservationOutcome::Advanced,
            Ok(None) => ObservationOutcome::Unobserved,
            Err(AssessmentError::Refused(reason)) => ObservationOutcome::Refused(reason),
            Err(AssessmentError::Stopped(stop)) => ObservationOutcome::Stopped(stop),
        }
    }

    #[implements("FSpec-FR-182-AC-5", "FSpec-FR-182-AC-12")]
    fn check(
        &self,
        approval: &Approval,
        request: &EffectRequest,
        manifest: &EffectAdapterManifest,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Option<()>, AssessmentError> {
        let decision = &approval.recommendation;
        let entry = decision["operation"]
            .as_str()
            .and_then(|op| manifest.entry(op))
            .ok_or(ObservationSubjectMismatch)?;
        let origin = &self.origin;
        let recording = &origin.recording;
        let selected = &origin.item["request"];
        let root = &selected["assessed_root"];
        for reference in [
            &recording["identity"],
            &root["observation"],
            &self.invocation["identity"],
            &self.pre["identity"],
            &self.post["identity"],
        ] {
            if reference["authority"] != entry.observer {
                return Err(AssessmentError::Refused(ObservationAuthorityMismatch));
            }
        }
        let instance = &approval.occurrence.instance;
        if selected["execution_instance"] != json!(instance)
            || recording["execution_instance"] != json!(instance)
        {
            return Err(AssessmentError::Refused(InstanceMismatch));
        }
        if origin.settled(instance).is_none() || origin.item["global"]["label"] == "refuted" {
            return Ok(None);
        }
        let Some((apply, attempt)) =
            origin.bound("attempt", |row| row["keys"]["attempt"] == request.identity)
        else {
            return Ok(None);
        };
        if attempt["outcome"] != "successful" {
            return Ok(None);
        }
        let Some((advise, advice)) = origin.bound("recommend", |row| {
            row["record"]["node"] == decision["node"] && row["record"]["role"] == decision["role"]
        }) else {
            return Ok(None);
        };
        let prefix = &recording["lifecycle"]["prefix"];
        let source = &prefix[advise]["transition"];
        let applied = &prefix[apply]["transition"];
        if advise >= apply
            || source["step"] != "recommend"
            || applied["step"] != "attempt"
            || advice["record"] != *decision
            || source["recommendation"] != *decision
            || !same_application(applied, decision)
        {
            return Err(AssessmentError::Refused(ObservationSubjectMismatch));
        }
        let receiver = &decision["receiver"];
        let post: DocumentReference = serde_json::from_value(self.post["identity"].clone())
            .map_err(|_| AssessmentError::Refused(ObservationSubjectMismatch))?;
        let assessed = assessed_root(receiver, &post, bounds, storage).map_err(|error| match error {
            super::UnreadableReceiver::Invalid => {
                AssessmentError::Refused(ObservationProjectionInvalid)
            }
            super::UnreadableReceiver::Stopped(stop) => AssessmentError::Stopped(stop),
        })?;
        if post.identity.is_empty() || assessed != *root {
            return Err(AssessmentError::Refused(ObservationSubjectMismatch));
        }
        let fields = self
            .resolve(decision, request)
            .ok_or(AssessmentError::Refused(ObservationSubjectMismatch))?;
        let pre = self
            .snapshot(&self.pre, "pre", &fields)
            .ok_or(AssessmentError::Refused(ObservationSubjectMismatch))?;
        let post = self
            .snapshot(&self.post, "post", &fields)
            .ok_or(AssessmentError::Refused(ObservationSubjectMismatch))?;
        if pre == post {
            return Err(AssessmentError::Refused(NoDomainChange));
        }
        let native = |i: usize| {
            receiver_fields(&prefix[i]["post_state"], receiver, &fields)
                .map_err(|_| AssessmentError::Refused(ObservationProjectionInvalid))
        };
        let before = native(apply - 1)?;
        let after = native(apply)?;
        if pre != before || post != after {
            return Err(AssessmentError::Refused(DomainChangeMismatch));
        }
        Ok(Some(()))
    }

    /// Resolve operation and object by their full identities in the selected
    /// model. The invocation names parameters, while FR-822 orders them.
    #[implements("FSpec-FR-182-AC-12")]
    fn resolve(&self, decision: &Value, request: &EffectRequest) -> Option<Vec<&str>> {
        let invocation = &self.invocation;
        let receiver = &decision["receiver"];
        let object = &receiver["object_type"]["original"];
        let package = self.model["package"]["identity"].as_str()?;
        let context = invocation["context"].as_str()?;
        let reference = &invocation["self"];
        if invocation["format"] != "filament.state.invocation/v1"
            || invocation["identity"]["identity"] != request.identity
            || invocation["model"]["identity"] != package
            || object["package"] != package
            || object["node"] != context
            || receiver["identity"] != super::hex_of(reference["key"].as_str()?.as_bytes())
            || self.pre["identity"] == self.post["identity"]
        {
            return None;
        }
        let population = unique(
            self.model["populations"]
                .as_array()?
                .iter()
                .filter(|p| p["identity"] == reference["population"]),
        )?;
        if !population["members"]
            .as_array()?
            .contains(&invocation["context"])
        {
            return None;
        }
        let declared = unique(
            self.model["types"]
                .as_array()?
                .iter()
                .filter(|t| t["identity"] == context),
        )?;
        let operation = unique(
            declared["operations"]
                .as_array()?
                .iter()
                .filter(|op| op["name"] == invocation["operation"]),
        )?;
        let identity: Value = serde_json::from_str(decision["operation"].as_str()?).ok()?;
        if identity != json!({"package":package,"node":operation["identity"].as_str()?}) {
            return None;
        }
        let params = operation["params"].as_array()?;
        let supplied = invocation["parameters"].as_object()?;
        let args = decision["arguments"].as_array()?;
        if params.len() != args.len() || supplied.len() != args.len() {
            return None;
        }
        for (param, approved) in params.iter().zip(args) {
            if native_value(supplied.get(param["name"].as_str()?)?)? != *approved {
                return None;
            }
        }
        let fields = declared["fields"].as_array()?;
        fields.iter().map(|field| field["name"].as_str()).collect()
    }

    #[implements("FSpec-FR-182-AC-12")]
    fn snapshot(
        &self,
        snapshot: &Value,
        phase: &str,
        fields: &[&str],
    ) -> Option<BTreeMap<String, Value>> {
        let invocation = &self.invocation;
        let reference = &invocation["self"];
        if snapshot["format"] != "filament.state.snapshot/v1"
            || snapshot["observation"] != phase
            || snapshot["identity"] != invocation[phase]["identity"]
            || snapshot["model"] != invocation["model"]
            || snapshot["invocation"]
                != json!({"authority":invocation["identity"]["authority"],"identity":invocation["identity"]["identity"]})
        {
            return None;
        }
        let population = unique(
            snapshot["populations"]
                .as_array()?
                .iter()
                .filter(|p| p["population"] == reference["population"]),
        )?;
        if population["complete"] != true {
            return None;
        }
        let object = unique(
            population["objects"]
                .as_array()?
                .iter()
                .filter(|object| object["key"] == reference["key"]),
        )?;
        if object["type"] != invocation["context"]
            || object["fields"].as_object()?.len() != fields.len()
        {
            return None;
        }
        fields
            .iter()
            .map(|name| Some(((*name).to_owned(), native_value(&object["fields"][*name])?)))
            .collect()
    }
}

// The snapshot and native key use different spellings. Decline unsupported
// field shapes instead of projecting a partial change.
fn native_value(value: &Value) -> Option<Value> {
    if let Some(boolean) = value.as_bool() {
        return Some(json!({"type":"boolean","value":boolean}));
    }
    let members = value.as_object()?;
    let (kind, scalar) = unique(members.iter())?;
    match kind.as_str() {
        "integer" | "string" => Some(json!({"type":kind, "value":scalar.as_str()?})),
        _ => None,
    }
}
