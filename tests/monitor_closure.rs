// SPDX-License-Identifier: AGPL-3.0-or-later
//! Plan-authority admission and selected type closure from a genuine PlanRoot.

mod support;

use filament_driver::monitor::{
    MonitorPreparationErrorCode, MonitorPreparationLimits, collect_monitor_closure_rows,
    prepare_monitor,
};
use filament_exact::Cancel;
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
    prepare_with_fixture_workspace(
        selected,
        additional,
        wrong_dimension,
        limits,
        cancel,
        1 << 20,
    )
}

fn prepare_with_fixture_workspace(
    selected: &str,
    additional: &str,
    wrong_dimension: bool,
    limits: MonitorPreparationLimits,
    cancel: &Cancel,
    workspace_bytes: u64,
) -> Result<
    filament_driver::monitor::PreparedMonitorProgram,
    filament_driver::monitor::MonitorPreparationError,
> {
    let fixture =
        monitor_fixture::fixture_with_workspace(selected, "counter", additional, workspace_bytes);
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

/// A clause with repeated conjunctions, so the driver's recursive lowering
/// path reaches several nested expression levels under the same storage owner.
fn deep_chain_clause(terms: usize) -> String {
    let atoms = vec!["holds(candidate.versionNumber = 2)"; terms].join(" and ");
    format!(
        r#"temporal C using timed over (candidate: Selected::ConfigVersion) clock "model-time" on origin {{
    always ({atoms} implies eventually[0 ms, 3 ms] holds(candidate.versionNumber = 3))
}}"#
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
    let (types, records) = rows
        .read_closure(&cancel, |_, closure, facts| {
            (
                closure.exact_types().len(),
                facts.source_records.len() + facts.source_tuples.len() + facts.source_unions.len(),
            )
        })
        .expect("closure reads");
    assert!(types > 0);
    assert!(records > 0);
}

#[trace("TC-033", "FR-019-AC-8")]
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
    let cancel = Cancel::new();
    prepare("C", STEP_ONE, false, LIMITS, &cancel).expect("public monitor preparation succeeds");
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

#[trace("TC-033", "FR-019-AC-3")]
#[test]
fn recursive_lowering_stops_under_a_small_storage_owner() {
    let clause = deep_chain_clause(1);
    let cancel = Cancel::new();
    let error = prepare_with_fixture_workspace(
        "C",
        &clause,
        false,
        MonitorPreparationLimits {
            value_occurrences: LIMITS.value_occurrences,
            storage: filament_driver::monitor::lowering::LOWER_FRAME_BYTES as u64 - 1,
        },
        &cancel,
        64 << 20,
    )
    .err()
    .expect("recursive lowering cannot exceed the preparation storage bound");
    assert_eq!(error.code(), MonitorPreparationErrorCode::Storage);

    let ample = Cancel::new();
    prepare_with_fixture_workspace(
        "C",
        &clause,
        false,
        MonitorPreparationLimits {
            value_occurrences: LIMITS.value_occurrences,
            storage: 64 << 20,
        },
        &ample,
        64 << 20,
    )
    .expect("the same recursive clause lowers with ample storage");
}
