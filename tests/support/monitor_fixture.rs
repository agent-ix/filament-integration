// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared authentic timed PlanRoot production, admission and request support.

use std::{path::PathBuf, process::Command};

use filament_contract_ir::{
    CheckedNodeId, CheckedOccurrenceRole, CheckedPackageDispatchResult, CheckedPackageReadLimits,
    CheckedPackageV2, CheckedRational, CheckedSelectionRole, CheckedTerm, SelectedFactRows,
    read_checked_package,
};
use filament_driver::monitor::{
    MonitorPreparationLimits, MonitorPreparationRequest, MonitorSelection,
};
use filament_exact::{Cancel, Integer, Rational};
use fsl_analyze::monitor_root::{PlanRoot, PlanRootRequest, emit_plan_root};
use fsl_model_intake::package_input;
use fsl_package::Emission;
use fsl_replay::SourceIdentity;
use fsl_replay::{MonitorTarget, TimingObligationSettings, spine::SpineLimits};
use fsl_semantics::library::LibraryName;

/// A second authored claim with the legacy identical clause body.
pub const SAME_CLAUSE_TWIN: &str = r#"temporal TwinMonitor using timed over (candidate: Selected::ConfigVersion) clock "model-time" on origin {
    eventually[0 ms, 4 ms] holds(candidate.versionNumber >= 0)
}"#;

/// A distinct second clause for original-subject mapping controls.
pub const DISTINCT_CLAUSE: &str = r#"temporal OtherMonitor using timed over (candidate: Selected::ConfigVersion) clock "model-time" on origin {
    eventually[0 ms, 3 ms] holds(candidate.versionNumber >= 1)
}"#;

/// Native producer output, strict admission and original witness holders.
pub struct Fixture {
    /// Strictly admitted native package.
    pub package: Box<CheckedPackageV2>,
    /// Native evidence extended with the selected domain document.
    pub evidence: filament_contract_ir::CheckedPackageEvidence,
    /// Independently supplied hardware counter expectation.
    pub counter: &'static str,
    /// Original paired producer plan and final emission.
    root: PlanRoot,
    /// Exact producer capacities joined to final admitted subformula IDs.
    pub buffers: Vec<(CheckedNodeId, Box<str>)>,
}

impl Fixture {
    /// Borrow the original producer subject from its retained plan.
    pub fn subject(&self) -> &fsl_replay::MonitorSubject {
        self.root.plan().subject()
    }

    /// Take the original producer root, consuming the fixture.
    pub fn into_root(self) -> PlanRoot {
        self.root
    }

    /// Borrow the original final emission paired with the retained plan.
    pub fn emission(&self) -> &Emission {
        self.root.emission()
    }
}

/// Produce and strictly admit a selected clause with the requested companion source.
pub fn fixture(selected: &str, counter: &'static str, additional_clause: &str) -> Fixture {
    fixture_with_workspace(selected, counter, additional_clause, 1 << 20)
}

/// Produce the same admitted source with a separately named finite workspace
/// for fixtures whose source closure is intentionally deep.
pub fn fixture_with_workspace(
    selected: &str,
    counter: &'static str,
    additional_clause: &str,
    workspace_bytes: u64,
) -> Fixture {
    let owner = crate::support::request_owner::RequestOwner::new();
    let target = MonitorTarget {
        counter: counter.to_owned(),
        unit: "ms".to_owned(),
        width_bits: 16,
        uncertainty: Rational::from_parts(
            &Integer::zero(),
            &Integer::one(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("zero uncertainty admits"),
        max_event_rate: Some(
            Rational::from_parts(
                &Integer::from(2_u64),
                &Integer::one(),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("event rate admits"),
        ),
        max_reading_gap: 100,
        max_activations: 8,
    };
    fixture_for_with_workspace(
        selected,
        counter,
        additional_clause,
        "",
        "ms",
        &target,
        workspace_bytes,
    )
}

/// As [`fixture`], with extra unit declarations, the declared time unit of
/// the model's time source, and an explicit hardware target.
pub fn fixture_for(
    selected: &str,
    counter: &'static str,
    additional_clause: &str,
    extra_units: &str,
    time_unit: &str,
    target: &MonitorTarget,
) -> Fixture {
    fixture_for_with_workspace(
        selected,
        counter,
        additional_clause,
        extra_units,
        time_unit,
        target,
        1 << 20,
    )
}

/// As [`fixture_for`], with an explicit workspace ceiling for source admission.
pub fn fixture_for_with_workspace(
    selected: &str,
    counter: &'static str,
    additional_clause: &str,
    extra_units: &str,
    time_unit: &str,
    target: &MonitorTarget,
    workspace_bytes: u64,
) -> Fixture {
    try_fixture_for_with_workspace(
        selected,
        counter,
        additional_clause,
        extra_units,
        time_unit,
        target,
        workspace_bytes,
    )
    .expect("actual final PlanRoot producer")
}

/// As [`fixture_for`], returning the producer's refusal instead of panicking.
pub fn try_fixture_for(
    selected: &str,
    counter: &'static str,
    additional_clause: &str,
    extra_units: &str,
    time_unit: &str,
    target: &MonitorTarget,
) -> Result<Fixture, fsl_analyze::monitor_root::PlanRootRefusal> {
    try_fixture_for_with_workspace(
        selected,
        counter,
        additional_clause,
        extra_units,
        time_unit,
        target,
        1 << 20,
    )
}

/// As [`try_fixture_for`], with an explicit workspace ceiling for source
/// admission.
pub fn try_fixture_for_with_workspace(
    selected: &str,
    counter: &'static str,
    additional_clause: &str,
    extra_units: &str,
    time_unit: &str,
    target: &MonitorTarget,
    workspace_bytes: u64,
) -> Result<Fixture, fsl_analyze::monitor_root::PlanRootRefusal> {
    let owner = crate::support::request_owner::RequestOwner::with_cancel(
        crate::support::request_owner::test_value_limits(),
        Cancel::new(),
        workspace_bytes,
    );
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--format-version", "1", "--offline"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("resolved dependency metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages_in_graph = metadata["packages"].as_array().unwrap();
    let drivers = packages_in_graph
        .iter()
        .filter(|package| package["name"] == "filament-driver")
        .collect::<Vec<_>>();
    let [driver] = drivers.as_slice() else {
        panic!("one actual Driver consumer in the resolved graph");
    };
    let driver_edges = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == driver["id"])
        .expect("actual Driver dependency edges");
    let replay_id = &driver_edges["deps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|dependency| dependency["name"] == "fsl_replay")
        .expect("Driver's selected original replay owner")["pkg"];
    let manifest = packages_in_graph
        .iter()
        .find(|package| package["id"] == *replay_id)
        .expect("original selected replay package")["manifest_path"]
        .as_str()
        .unwrap();
    let path = PathBuf::from(manifest);
    let document = std::fs::read(
        path.parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples/config-version/model.semantic-ir.json"),
    )
    .unwrap();
    let document_value: serde_json::Value = serde_json::from_slice(&document).unwrap();
    let identity = document_value["package"]["identity"].as_str().unwrap();
    let packages = package_input([document.as_slice()], &owner.bounds, &owner.workspace).unwrap();
    let text = format!(
        r#"language "ix:native" edition "1-draft";
profile v = "filament.value.complete/v1";
profile timed = "filament.temporal.timed/v1";
profile complete = "filament.temporal.complete/v1";
model Selected = "{identity}";
dimension Time;
unit second : Time = rational(1, 1);
unit ms : Time = rational(1, 1000) * second;
time Selected dense unit {time_unit};
{extra_units}
temporal SelectedMonitor using timed over (candidate: Selected::ConfigVersion) clock "model-time" on origin {{
    eventually[0 ms, 4 ms] holds(candidate.versionNumber >= 0)
}}
{additional_clause}
"#
    );
    let source = SourceIdentity::new("agent-ix", "monitor-preparation");
    let name = LibraryName::new("agent-ix/monitor-preparation").unwrap();
    let root = emit_plan_root(
        &PlanRootRequest {
            source: &source,
            path: "monitor-preparation.native",
            bytes: text.as_bytes(),
            packages: &packages,
            package_name: &name,
            limits: SpineLimits::default(),
            clause: selected,
            target,
            settings: &TimingObligationSettings::default(),
            bounds: &owner.bounds,
            storage: &owner.workspace,
        },
        &owner.cancel,
    )?;
    let mut evidence = root.emission().evidence().clone();
    let original_document = packages
        .iter()
        .find(|(selected, _)| selected.as_str() == identity)
        .expect("the original model input selected under its declared identity")
        .1
        .to_json_bytes();
    evidence
        .insert_domain_package_document(identity, original_document)
        .expect("emission retains the same original admitted model document bytes");
    let package =
        match read_checked_package(root.emission().package().bytes(), read_limits(), &evidence) {
            CheckedPackageDispatchResult::AdmittedV2(package) => package,
            other => panic!("strict final package admission: {other:?}"),
        };
    // Capacity values are selected from the producer-owned plan rather than
    // recomputed by the driver. Retain its independently produced values and
    // use the final emission's exact subformula identities.
    let plan = package.monitor_plans().next().unwrap();
    assert_eq!(plan.buffers().len(), root.plan().buffers().len());
    let buffers = plan
        .buffers()
        .zip(root.plan().buffers())
        .map(|(buffer, (_, capacity))| {
            (
                buffer.subformula().clone(),
                capacity.to_string().into_boxed_str(),
            )
        })
        .collect();
    Ok(Fixture {
        package,
        evidence,
        counter,
        root,
        buffers,
    })
}

/// Construct independent inputs using the caller-selected original Claim ordinal.
pub fn with_request(
    fixture: &Fixture,
    ordinal: u64,
    test: impl FnOnce(MonitorPreparationRequest<'_>),
) {
    let package = fixture.package.as_ref();
    let plan = package.monitor_plans().next().unwrap();
    assert_eq!(package.monitor_plans().len(), 1);
    let source = package
        .source_map()
        .iter()
        .find(|row| {
            row.node_id == *plan.clause()
                && row.role == CheckedOccurrenceRole::Claim
                && row.ordinal == ordinal
        })
        .unwrap();
    let CheckedTerm::Application { arguments, .. } = package.term(plan.clause()).unwrap() else {
        panic!("clause application");
    };
    let CheckedTerm::Reference { target: subject } = &arguments[0] else {
        panic!("original over parameter");
    };
    let profile = package
        .lock()
        .profile_selections
        .iter()
        .find(|profile| {
            profile.role == CheckedSelectionRole::TemporalProfile
                && profile.definition.identity.ends_with("temporal.timed/v1")
        })
        .unwrap();
    let clock = package
        .temporal_bindings()
        .unwrap_or_default()
        .iter()
        .find(|row| row.declaration == *plan.clause() && row.occurrence == source.ordinal);
    let tick = fixture
        .emission()
        .selected_source_unit_rows()
        .iter()
        .find(|row| {
            row.qualified_declaration
                .last()
                .is_some_and(|name| name.as_ref() == "ms")
        })
        .unwrap();
    // Producer witness materialization has its own finite owner allowance;
    // its charges precede the independent driver preparation request.
    let owner = crate::support::request_owner::RequestOwner::with_cancel(
        crate::support::request_owner::test_value_limits(),
        Cancel::new(),
        8 * 1024 * 1024,
    );
    let equality =
        fsl_package::equality_witness(fixture.emission(), package, &owner.bounds, &owner.workspace)
            .expect("native equality witness materialization within the fixture allowance");
    assert_eq!(
        equality.facts().len(),
        fixture
            .emission()
            .equality_fact_witness_rows()
            .iter()
            .filter(|row| row.selected_for_emission())
            .count()
    );
    let rate = CheckedRational {
        numerator: "2".into(),
        denominator: "1".into(),
    };
    let uncertainty = CheckedRational {
        numerator: "0".into(),
        denominator: "1".into(),
    };
    let request = MonitorPreparationRequest {
        package,
        selection: MonitorSelection::new(package, plan.node_id()),
        package_lock: package.lock(),
        root_key: plan.structural_key(),
        entry_keys: [
            plan.init().structural_key(),
            plan.on_event().structural_key(),
            plan.on_watermark().structural_key(),
            plan.on_gap().structural_key(),
        ],
        clause: plan.clause(),
        subject,
        occurrence: source,
        profile,
        clock_binding: clock,
        counter: fixture.counter,
        tick_unit: &tick.structural_node,
        counter_width_bits: 16,
        max_reading_gap: 100,
        max_event_rate: &rate,
        uncertainty: &uncertainty,
        buffers: &fixture.buffers,
        activation_capacity: "8",
        witnesses: SelectedFactRows {
            declarations: fixture.emission().selected_exact_declaration_rows(),
            fields: fixture.emission().selected_exact_field_rows(),
            source_units: fixture.emission().selected_source_unit_rows(),
            equality_applications: equality.applications(),
            equality_facts: equality.facts(),
        },
        limits: MonitorPreparationLimits {
            value_occurrences: 100_000,
            storage: 8 * 1024 * 1024,
        },
    };
    test(request);
}

/// Explicit native read allowances shared by fixture construction and controls.
pub fn read_limits() -> CheckedPackageReadLimits {
    CheckedPackageReadLimits {
        bytes: 16 * 1024 * 1024,
        nodes: 100_000,
        edges: 1_000_000,
        occurrences: 1_000_000,
        diagnostics: 1_000,
    }
}
