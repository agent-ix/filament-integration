// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Build the recording from actual FSL successors. A model-only
//! counterexample picks one path, so it cannot supply both legal choices
//! for a substitution control or all outcomes for a recovery control.

use super::*;
use filament_checked::key::DeclarationKey;
use filament_exact::{Cancel, ScalarLimits};
use filament_semantic_value::identity_limits::IdentityLimits;
use fsl_eval::model_subject::{ModelInstance, ModelSubject, ProtocolSubject, RoleBinding};
use fsl_eval::simulation::model::{
    ExpansionLimits, ModelCheckInput, ModelSimulationRequest, ModelSystem, PopulationUniverse,
    SubjectRunLimits,
};
use fsl_eval::simulation::protocol::{ProtocolState, ProtocolSystem, Sc};
use fsl_eval::simulation::{SubjectSystem, TransitionSystem};
use fsl_package::NativeJoinBudget;
use fsl_replay::shared_wire::{protocol_transition_wire, StateLocus};
use fsl_semantics::model::observation::DocumentRef;
use std::sync::{Arc, Mutex};

pub(super) struct Walk<'system, 'model> {
    system: &'system ProtocolSystem<'model, Sc>,
    state: ProtocolState<Sc>,
    definitions: Vec<Value>,
    pub(super) prefix: Vec<Value>,
}

impl Walk<'_, '_> {
    /// Choose by the wire identity produced for each genuine successor.
    /// All state keys come from the selected successor, including control
    /// progress and registrations.
    pub(super) fn take(&mut self, step: &str, select: impl Fn(&Value) -> bool) -> Value {
        let (expansion, cut) = self
            .system
            .successors_bounded(&self.state)
            .expect("bounded expansion");
        assert_eq!(cut, Default::default());
        assert!(expansion.findings.is_empty());
        let mut choices = expansion
            .successors
            .into_iter()
            .filter_map(|(transition, state)| {
                let wire =
                    protocol_transition_wire(&transition).expect("native transition identity");
                (wire["step"] == step && select(&wire)).then_some((wire, state))
            });
        let (transition, next) = choices
            .next()
            .unwrap_or_else(|| panic!("no enabled {step} at {}", self.prefix.len()));
        let key = self
            .system
            .encoded_state_key(&next, self.system.identity_limits())
            .unwrap();
        self.prefix
            .push(json!({"transition":transition,"post_state":StateLocus::from(&key)}));
        self.state = next;
        transition
    }

    pub(super) fn definition(&self, name: &str) -> &Value {
        self.definitions
            .iter()
            .find(|key| key["path"].as_array().unwrap().last() == Some(&json!(name)))
            .expect("checked compensation")
    }

    pub(super) fn recovery(&self) -> &'static str {
        let instance = self.system.recording_instances(&self.state).next().unwrap();
        self.system
            .recording_recovery_summary(&self.state, instance)
            .unwrap()
    }
}

/// Use the same selected source, model and start document as the command
/// caller. The only stepper is FSL's own source protocol system.
pub(super) fn with_review<R>(case: &fsl::Case, inspect: impl FnOnce(&mut Walk<'_, '_>) -> R) -> R {
    let dir = case.directory.path();
    let request = &case.request["request"];
    let mut compile = json!({"format":"native-compile/1","request":{
        "program":request["program"],"models":request["models"],
        "handoff":{"directory":"review-handoff","package_name":request["program"]["source"]["identity"],
            "native_join":{"work_units":1_u64<<40,"storage":1_u64<<26}}
    }});
    if let Some(clocks) = request.get("clocks") {
        compile["request"]["clocks"] = clocks.clone();
    }
    let path = dir.join("compile.json");
    std::fs::write(&path, compile.to_string()).unwrap();
    fsl_command::command::compile(&fsl_command::command::CompileRequest::new(&path))
        .expect("compile Review");
    let checked =
        fsl_command::checked_handoff::compile(&dir.join("review-handoff")).expect("read Review");
    let initial = std::fs::read(dir.join("start.json")).unwrap();
    let snapshot: Value = serde_json::from_slice(&initial).unwrap();
    let start = DocumentRef {
        authority: snapshot["identity"]["authority"].as_str().unwrap().into(),
        identity: snapshot["identity"]["identity"].as_str().unwrap().into(),
    };
    let snapshots = BTreeMap::from([(start.clone(), initial)]);
    let population = DeclarationKey {
        package: "test/counter".into(),
        node: snapshot["populations"][0]["population"]
            .as_str()
            .unwrap()
            .into(),
    };
    let keys = snapshot["populations"][0]["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap().to_owned())
        .collect();
    let identity = IdentityLimits {
        input_bytes: 8_000_000,
    };
    let input = ModelCheckInput::source(checked.checked()).with_reference_budget(
        Arc::new(Mutex::new(NativeJoinBudget::new(
            1_000_000_000,
            1_000_000_000,
        ))),
        identity,
    );
    let simulation = ModelSimulationRequest {
        input,
        packages: checked.packages(),
        snapshots: &snapshots,
        initial: vec![start],
        universes: vec![PopulationUniverse {
            population: population.clone(),
            keys,
        }],
        limits: SubjectRunLimits {
            normalization: Default::default(),
            observation: Default::default(),
            expansion: ExpansionLimits {
                max_candidates: 1_000_000,
            },
            emit: checked.emit_limits(),
            meter: ScalarLimits {
                integer_bits: 1 << 20,
                decimal_digits: 1 << 20,
                scale_expansion: 1 << 20,
                text_input_bytes: 1 << 20,
                text_scalars: 1 << 20,
                normalized_scalars: 1 << 20,
                unit_edges: 1 << 20,
                value_occurrences: 1 << 20,
                work_units: 1 << 30,
                result_units: 1 << 30,
                projection_bytes: 1 << 30,
            },
        },
    };
    let subject = ProtocolSubject {
        model: ModelSubject {
            simulation,
            proof_bounds: vec![],
        },
        protocol: "Review".into(),
        over: ModelInstance {
            population,
            key: "counter".into(),
        },
        roles: ["Auditor", "Seller"]
            .into_iter()
            .map(|role| RoleBinding {
                role: role.into(),
                model: "test/counter".into(),
            })
            .collect(),
        capacities: vec![],
        memory: Default::default(),
    };
    let model = ModelSystem::new(subject.model.simulation.clone()).expect("admit Counter");
    let cancel = Cancel::new();
    model.cancel_plan_with(&cancel);
    let system = ProtocolSystem::new(model, &subject, Sc)
        .expect("native Review")
        .with_identity_limits(identity);
    let state = system
        .initial_iter()
        .next()
        .expect("start")
        .expect("one Review instance");
    let definitions = checked
        .checked()
        .checked()
        .protocol_node_keys("Review")
        .unwrap()
        .compensations()
        .values()
        .map(fsl_replay::spine::node_key_form)
        .collect();
    inspect(&mut Walk {
        system: &system,
        state,
        definitions,
        prefix: vec![],
    })
}
