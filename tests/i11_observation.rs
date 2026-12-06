// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Independent raw producer facts and full expected closed-query artifacts.

use filament_integration::i11::observation::{
    qualify_query_control, qualify_refund, OriginalConstructorFacts, QueryControl,
};
use filament_observation::authority::{self, query, Context, History, SubjectSelection};
use filament_observation::{Identity, ValueState, Visibility};
use ix_trace_rs::trace;

const PRODUCER: &[u8] = include_bytes!("fixtures/i11/native-facade/inputs/producer.json");
const ORIGINAL_FACTS: &[u8] =
    include_bytes!("fixtures/i11/native-facade/inputs/original-constructor-facts.json");

fn facts() -> OriginalConstructorFacts {
    serde_json::from_slice(ORIGINAL_FACTS).expect("original constructor facts")
}

#[test]
#[trace("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
fn original_refund_uses_real_producer_context_and_all_native_authority_components() {
    let evidence = qualify_refund(
        PRODUCER,
        facts(),
        authority::Limits::owner_max(),
        query::Limits::owner_max(),
    )
    .expect("real independent refund admission and strict owner reads");
    assert_eq!(evidence.qualified.records().len(), 1);
    let record = &evidence.qualified.records()[0];
    assert_eq!(record.source_identity.as_str(), "source:payments");
    assert_eq!(record.binding_identity.as_str(), "binding:refund");
    assert_eq!(record.schema_identity.as_str(), "schema:refund/v1");
    assert_eq!(record.unit.as_str(), "USD");
    assert_eq!(record.event_time_nanos, 10);
    assert_eq!(record.ingestion_time_nanos, Some(11));
    assert_eq!(record.visibility, Visibility::External);
    assert_eq!(record.clock_uncertainty_nanos, 2);
    assert_eq!(
        record.value,
        ValueState::Present {
            value_type: Identity::new("decimal"),
            canonical_value: "12.00".to_owned()
        }
    );
    assert_eq!(
        evidence.observation.payload().source_identity(),
        "source:payments"
    );
    assert_eq!(evidence.observation.payload().event_time_nanos(), "10");
    assert_eq!(
        evidence.observation.payload().ingestion_time_nanos(),
        Some("11")
    );
    assert_eq!(evidence.documents.len(), 11);
    assert_eq!(evidence.subject.scope_identity.as_str(), "window:O1");
    assert_eq!(
        evidence.authority.definition_identity.as_str(),
        "definition:qobs-owner"
    );
    assert_eq!(
        evidence.population.payload().required_members(),
        &["member:O1"]
    );
    assert_eq!(
        evidence.population.payload().observation_sources(),
        &["source:payments"]
    );
    for (_, document) in &evidence.documents {
        assert_eq!(document.authority(), &*evidence.authority);
        assert_eq!(document.subject(), &*evidence.subject);
        assert!(document.usage().wire_bytes > 0);
    }
    let serialized = serde_json::to_value(&evidence).expect("complete native owner observation");
    assert_eq!(
        serialized["documents"].as_array().expect("documents").len(),
        11
    );
    assert_eq!(
        serialized["query"],
        serde_json::to_value(evidence.evaluation.bytes()).expect("native bytes")
    );
    assert_eq!(serialized["limits"]["max_positions"], 10_000);
    assert_eq!(
        serialized["query_usage"]["input_bytes"],
        evidence.evaluation.usage().input_bytes
    );
}

#[test]
#[trace("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
fn adjacent_closed_windows_have_independent_full_native_results_and_one_shared_boundary_member() {
    let first = qualify_query_control(
        PRODUCER,
        facts(),
        QueryControl::FirstWindow,
        authority::Limits::owner_max(),
        query::Limits::owner_max(),
    )
    .expect("first real closed population");
    let second = qualify_query_control(
        PRODUCER,
        facts(),
        QueryControl::SecondWindow,
        authority::Limits::owner_max(),
        query::Limits::owner_max(),
    )
    .expect("second real closed population");
    // Independently authored packet artifacts predate the native facade. They are
    // immutable full-value oracles, never captured from these candidate calls.
    assert_eq!(
        first.evaluation.bytes(),
        include_bytes!("fixtures/i11/first-window-query.expected.json")
    );
    assert_eq!(
        second.evaluation.bytes(),
        include_bytes!("fixtures/i11/second-window-query.expected.json")
    );
    let query::Outcome::Complete(first_result) = first.evaluation.outcome() else {
        panic!("first closed query not complete");
    };
    let query::Outcome::Complete(second_result) = second.evaluation.outcome() else {
        panic!("second closed query not complete");
    };
    assert_eq!(first_result.value(), &query::AggregateValue::Count(2));
    assert_eq!(second_result.value(), &query::AggregateValue::Count(1));
    assert_eq!(
        first_result
            .participation()
            .map(|row| row.effect_identity())
            .collect::<Vec<_>>(),
        vec![b"shipment:start".as_slice(), b"shipment:last".as_slice()]
    );
    assert_eq!(
        second_result
            .participation()
            .map(|row| row.effect_identity())
            .collect::<Vec<_>>(),
        vec![b"shipment:boundary".as_slice()]
    );
    assert_eq!(
        first
            .qualified
            .records()
            .iter()
            .map(|record| record.event_time_nanos)
            .collect::<Vec<_>>(),
        vec![0, 29]
    );
    assert_eq!(
        second
            .qualified
            .records()
            .iter()
            .map(|record| record.event_time_nanos)
            .collect::<Vec<_>>(),
        vec![30]
    );
    assert_ne!(first.population.identity(), second.population.identity());
    assert_ne!(first.closure.identity(), second.closure.identity());
    assert_ne!(
        first.lineage.document().identity(),
        second.lineage.document().identity()
    );
}

#[test]
#[trace("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
fn closed_snapshot_uses_explicit_members_and_native_exposure_order_outside_window_time_range() {
    let snapshot = qualify_query_control(
        PRODUCER,
        facts(),
        QueryControl::ClosedSnapshot,
        authority::Limits::owner_max(),
        query::Limits::owner_max(),
    )
    .expect("actual admitted closed snapshot");
    assert_eq!(
        snapshot.evaluation.bytes(),
        include_bytes!("fixtures/i11/snapshot-query.expected.json")
    );
    let query::Outcome::Complete(result) = snapshot.evaluation.outcome() else {
        panic!("snapshot not complete");
    };
    assert_eq!(result.value(), &query::AggregateValue::Count(2));
    assert_eq!(
        result
            .participation()
            .map(|row| row.effect_identity())
            .collect::<Vec<_>>(),
        vec![b"shipment:S2".as_slice(), b"shipment:S1".as_slice()]
    );
    assert_eq!(
        snapshot
            .qualified
            .records()
            .iter()
            .map(|record| record.event_time_nanos)
            .collect::<Vec<_>>(),
        vec![-100, 100]
    );
    assert_eq!(snapshot.subject.scope_identity.as_str(), "snapshot:O1");
    assert_eq!(
        snapshot.population.payload().required_members(),
        &["member:refund:0", "member:refund:1"]
    );
    for (position, row) in result.participation().enumerate() {
        assert_eq!(row.position(), u64::try_from(position).expect("position"));
        assert!(row.predicate_matches());
        assert!(row.included());
    }
}

#[test]
#[trace("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
fn original_native_bytes_refuse_foreign_subject_cutoff_or_closure_selections() {
    let evidence = qualify_refund(
        PRODUCER,
        facts(),
        authority::Limits::owner_max(),
        query::Limits::owner_max(),
    )
    .expect("original owner artifacts");
    let foreign_subject = SubjectSelection {
        scope_identity: Identity::new("window:foreign"),
        population_identity: evidence.subject.population_identity.clone(),
    };
    let context = Context::new(
        History::batch(&evidence.qualified),
        &evidence.authority,
        &foreign_subject,
        1,
        None,
    );
    let foreign_scope = authority::observation::read(
        evidence.observation.bytes(),
        context,
        &evidence.selections.observation,
        evidence.limits,
    )
    .expect_err("foreign independent scope must refuse");
    assert_ne!(foreign_scope.detail(), "");
    let context = Context::new(
        History::batch(&evidence.qualified),
        &evidence.authority,
        &evidence.subject,
        1,
        None,
    );
    let foreign_cutoff = authority::observation::Selection::new(
        evidence.qualified.records()[0].identity.clone(),
        authority::observation::CutoffSelection::new(
            Identity::new("clock:event-time"),
            Identity::new("1"),
            41,
            authority::observation::CutoffRule::IngestionTimeAtOrBefore,
            Identity::new("1"),
        ),
    );
    let cutoff_error = authority::observation::read(
        evidence.observation.bytes(),
        context,
        &foreign_cutoff,
        evidence.limits,
    )
    .expect_err("canonical bytes cannot authorize another cutoff");
    assert!(cutoff_error.usage().wire_bytes > 0);
    let foreign_closure = authority::closure::Selection::new(
        Identity::new("clock:event-time"),
        Identity::new("1"),
        vec![Identity::new("source:foreign")],
        authority::TemporalBoundary::TimestampedEvent {
            lower_nanos: 0,
            upper_inclusive_nanos: 29,
            carrier_end_exclusive_nanos: 30,
            watermark_nanos: 30,
        },
        authority::OpenClosed::Closed,
    );
    let closure_error = authority::closure::read(
        evidence.closure.bytes(),
        context,
        &foreign_closure,
        evidence.limits,
    )
    .expect_err("foreign independent source/closure must refuse");
    assert_ne!(closure_error.detail(), "");
}
