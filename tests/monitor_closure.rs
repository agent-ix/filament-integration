// SPDX-License-Identifier: AGPL-3.0-or-later
//! Plan-authority admission and selected type closure from a genuine PlanRoot.

mod support;

use filament_contract_runtime::monitor::{Program, StepBudget};
use filament_driver::monitor::{
    MonitorPreparationErrorCode, MonitorPreparationLimits, collect_monitor_closure_rows,
    prepare_monitor,
};
use filament_exact::{Cancel, Integer, Rational, ValueLimits, ValueType};
use filament_semantic_value::unit::NominalUnitForm;
use fsl_analyze::monitor_root::{PlanAuthoritySelection, PlanAuthorityValidationCaps};
use ix_trace_rs::trace;

/// Native PlanRoot support shared by monitor integration suites.
#[path = "support/monitor_fixture.rs"]
pub mod monitor_fixture;
/// Genuine observation-owner progress admission.
#[path = "support/observation.rs"]
pub mod observation;

fn caps() -> PlanAuthorityValidationCaps {
    PlanAuthorityValidationCaps {
        read: monitor_fixture::read_limits(),
        order: filament_canonical::Limits::new(1 << 20),
    }
}

/// The TC-200 step-1 clause, selected by name over the shared fixture unit.
const STEP_ONE: &str = r#"temporal C using timed over (candidate: Selected::ConfigVersion) clock "model-time" on origin {
    always (holds(candidate.versionNumber = 2) implies eventually[0 ms, 3 ms] holds(candidate.versionNumber = 3))
}"#;

const LIMITS: MonitorPreparationLimits = MonitorPreparationLimits {
    value_occurrences: 100_000,
    storage: 100_000_000,
};

fn authority_rows(
    selected: &str,
    additional: &str,
    limits: MonitorPreparationLimits,
    cancel: &Cancel,
) -> Result<
    filament_driver::monitor::MonitorClosureRows,
    filament_driver::monitor::MonitorPreparationError,
> {
    let fixture = monitor_fixture::fixture(selected, "counter", additional);
    let root = fixture.into_root();
    let (progress, subject) = observation::admitted(Some(vec![observation::row(&root)]));
    let source = root.checked_unit().source().identity().clone();
    let claim = root.plan().subject().clone();
    let clock = observation::clock();
    let observation_source = observation::source();
    collect_monitor_closure_rows(
        root,
        PlanAuthoritySelection {
            source: &source,
            claim: &claim,
            observation_subject: &subject,
            observation_clock: &clock,
            observation_source: &observation_source,
        },
        Some(progress),
        caps(),
        limits,
        cancel,
    )
}

/// Build the prepared program and hand its retained layout and types to `inspect`.
fn with_prepared_program(inspect: impl FnOnce(&Program, &dyn Fn(u64) -> Rational)) {
    let owner = support::request_owner::RequestOwner::new();
    let cancel = Cancel::new();
    let limit = 1_000_000;
    let budget = StepBudget {
        work: limit,
        scalar: ValueLimits {
            integer_bits: limit,
            decimal_digits: limit,
            scale_expansion: limit,
            text_input_bytes: limit,
            text_scalars: limit,
            normalized_scalars: limit,
            unit_edges: limit,
            value_occurrences: limit,
        },
        stack_frames: 100_000,
        scratch_elements: 1_000_000,
        scratch_bytes: 1 << 30,
        retained_bytes: 1 << 30,
    };
    let prepared = prepare("C", STEP_ONE, false, LIMITS, &cancel)
        .expect("public monitor preparation succeeds")
        .build(budget, &cancel)
        .expect("the prepared program builds");
    let whole = |value: u64| {
        Rational::from_parts(
            &Integer::from(value),
            &Integer::from(1_u64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("nonzero denominator")
    };
    inspect(prepared.monitor().program(), &whole);
}

fn prepare(
    selected: &str,
    additional: &str,
    wrong_dimension: bool,
    limits: MonitorPreparationLimits,
    cancel: &Cancel,
) -> Result<
    filament_driver::monitor::PreparedMonitorProgram,
    filament_driver::monitor::MonitorPreparationError,
> {
    let fixture = monitor_fixture::fixture(selected, "counter", additional);
    let time_dimension = fixture
        .package
        .resolved_graph()
        .nodes
        .iter()
        .find(|node| &*node.semantic_form == "dimension")
        .expect("the declared Time dimension")
        .node_id
        .clone();
    let other_node = fixture
        .package
        .resolved_graph()
        .nodes
        .iter()
        .find(|node| &*node.semantic_form == "unit")
        .expect("the fixture declares a unit distinct from its Time dimension")
        .node_id
        .clone();
    let root = fixture.into_root();
    let expected_dimension = if wrong_dimension {
        other_node
    } else {
        time_dimension
    };
    let (progress, subject) = observation::admitted(Some(vec![observation::row(&root)]));
    let source = root.checked_unit().source().identity().clone();
    let claim = root.plan().subject().clone();
    let clock = observation::clock();
    let observation_source = observation::source();
    prepare_monitor(
        root,
        PlanAuthoritySelection {
            source: &source,
            claim: &claim,
            observation_subject: &subject,
            observation_clock: &clock,
            observation_source: &observation_source,
        },
        Some(progress),
        caps(),
        &expected_dimension,
        limits,
        cancel,
    )
}

#[trace("TC-033", "FR-019-AC-1")]
#[test]
fn genuine_plan_root_admits_authority_and_reads_the_selected_closure() {
    let cancel = Cancel::new();
    let mut rows =
        authority_rows("SelectedMonitor", "", LIMITS, &cancel).expect("genuine root admits");
    rows.read_closure(&cancel, |authority, closure, _facts| {
        assert_eq!(
            closure.authority().order_value(),
            authority.admitted_order()
        );
        assert_eq!(
            closure.authority().progress_association(),
            authority.progress_context()
        );
        assert!(!closure.exact_types().is_empty());
    })
    .expect("closure reads");
}

#[trace("TC-033", "FR-019-AC-3")]
#[test]
fn a_starved_budget_stops_with_a_storage_code() {
    let cancel = Cancel::new();
    let error = authority_rows(
        "SelectedMonitor",
        "",
        MonitorPreparationLimits {
            value_occurrences: 100_000,
            storage: 1,
        },
        &cancel,
    )
    .err()
    .expect("starved");
    assert_eq!(error.code(), MonitorPreparationErrorCode::Storage);
}

#[trace("TC-033", "FR-019-AC-5")]
#[test]
fn cancellation_before_admission_returns_cancelled() {
    let cancel = Cancel::new();
    cancel.cancel(filament_exact::CancelCause::Requested);
    let error = authority_rows("SelectedMonitor", "", LIMITS, &cancel)
        .err()
        .expect("cancelled");
    assert_eq!(error.code(), MonitorPreparationErrorCode::Cancelled);
}

#[trace("TC-033", "FR-019-AC-6")]
#[test]
fn the_step_one_monitor_declarations_are_retained_in_the_selected_closure() {
    let cancel = Cancel::new();
    let mut rows = authority_rows("C", STEP_ONE, LIMITS, &cancel).expect("genuine root admits");
    let expected = rows
        .read_closure(&cancel, |_, closure, facts| {
            assert!(!closure.exact_types().is_empty());
            facts.source_records.len() + facts.source_tuples.len() + facts.source_unions.len()
        })
        .expect("closure reads");
    assert!(expected > 0);
    with_prepared_program(|program, _| {
        assert_eq!(program.types().composites().count(), expected);
    });
}

#[trace("TC-033", "FR-019-AC-9")]
#[test]
fn a_tick_unit_of_another_dimension_is_a_target_mismatch() {
    let cancel = Cancel::new();
    let error = prepare("C", STEP_ONE, true, LIMITS, &cancel)
        .err()
        .expect("mismatch");
    assert_eq!(error.code(), MonitorPreparationErrorCode::TargetMismatch);
}

#[trace("TC-033", "FR-019-AC-1")]
#[test]
fn the_step_one_plan_builds_a_runtime_monitor_under_the_same_owner() {
    with_prepared_program(|program, whole| {
        let layout = program.layout();
        assert!(!layout.package_lock.is_empty());
        assert!(!layout.clock_binding.is_empty());
        assert!(!layout.admitted_order.is_empty());
        // The fixture's independently authored target premises.
        assert_eq!(layout.counter, "counter");
        assert_eq!(layout.counter_width_bits, 16);
        assert_eq!(layout.max_reading_gap, 100);
        assert_eq!(layout.activation_capacity, Integer::from(8_u64));
        assert_eq!(layout.max_event_rate, whole(2));
        assert_eq!(layout.uncertainty, whole(0));
        assert_eq!(layout.buffers.len(), 1);
        assert!(layout.buffers[0].capacity > Integer::zero());

        let entry = |id| program.function(id).expect("a retained entry function");
        let (init, event, watermark, gap) = (
            entry(layout.entries.init),
            entry(layout.entries.on_event),
            entry(layout.entries.on_watermark),
            entry(layout.entries.on_gap),
        );
        assert!(init.parameters.is_empty());
        assert_eq!(init.result, layout.state.value_type);
        assert_eq!(event.parameters.len(), 3);
        assert_eq!(event.parameters[0], layout.state.value_type);
        assert_eq!(event.parameters[1], ValueType::Integer);
        assert_eq!(event.parameters[2], layout.inputs.value_type);
        assert_eq!(watermark.parameters.len(), 3);
        assert_eq!(watermark.parameters[0], layout.state.value_type);
        assert_eq!(watermark.parameters[1], ValueType::Integer);
        assert_eq!(watermark.parameters[2], layout.scope.value_type);
        assert_eq!(gap.parameters.len(), 2);
        assert_eq!(gap.parameters[0], layout.state.value_type);
        assert_eq!(gap.parameters[1], ValueType::Integer);
        for step in [event, watermark, gap] {
            assert_eq!(step.result, layout.step_result.value_type);
        }
        let mut keys = vec![&init.key, &event.key, &watermark.key, &gap.key];
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 4);

        let node = program
            .types()
            .units()
            .nominal_node(&layout.tick_unit)
            .expect("the tick unit is declared in the unit table");
        let NominalUnitForm::Unit { dimension, .. } = &node.form else {
            panic!("the tick unit is a unit node");
        };
        assert_eq!(dimension, &layout.time_dimension);
    });
}

#[trace("TC-033", "FR-019-AC-1")]
#[test]
fn the_producers_source_records_declare_every_member_required() {
    let cancel = Cancel::new();
    let mut rows = authority_rows("C", STEP_ONE, LIMITS, &cancel).expect("genuine root admits");
    rows.read_closure(&cancel, |_, _, facts| {
        assert!(!facts.source_records.is_empty());
        for record in facts.source_records {
            for member in &record.members {
                assert_eq!(
                    member.presence,
                    filament_exact::Presence::Required,
                    "{} declares {} optional",
                    record.qualified_declaration.join("."),
                    member.admitted_name
                );
            }
        }
    })
    .expect("closure reads");
}

#[trace("TC-033", "FR-019-AC-3")]
#[test]
fn a_preparation_storage_denial_is_reported_as_a_storage_stop() {
    let cancel = Cancel::new();
    let error = prepare(
        "C",
        STEP_ONE,
        false,
        MonitorPreparationLimits {
            value_occurrences: LIMITS.value_occurrences,
            storage: 1,
        },
        &cancel,
    )
    .err()
    .expect("the preparation owner denies its storage limit");
    assert_eq!(error.code(), MonitorPreparationErrorCode::Storage);
}
