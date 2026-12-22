// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-276 producer-origin sequence, map and fold cancellation/retry evidence.

mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{
    CancelCause, CollectionKind, CollectionType, Integer, IntegerInterval, Outcome, Value,
    ValueType,
};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_semantics::model::object_environment::ObjectEnvironment;
use ix_trace_rs::trace;

const SOURCE: &str = "language \"ix:native\" edition \"1-draft\";\n\
profile v = \"filament.value.complete/v1\";\n\
type Small = Int[0, 3];\n\
type Total = Integer;\n\
function sequence_route using v(s: Sequence<Small>[1, 2]): Sequence<Small>[1, 2] pure { sequence[0, 1] }\n\
function map_route using v(s: Sequence<Small>[1, 2]): Sequence<Small>[1, 2] pure { map(x in s: x + 1) }\n\
function fold_route using v(s: Sequence<Small>[1, 2]): Total pure { fold<Total>(acc, x in s: acc + x, identity: 0) }\n";

fn checked_source() -> fsl_replay::spine::CheckedUnit {
    use fsl_replay::spine;

    let owner = support::request_owner::RequestOwner::new();
    let parsed = spine::parse(
        &spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("local", "source:fr276-sequences.native"),
            path: "fr276-sequences.native",
            bytes: SOURCE.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("producer sequence/map/fold source parses");
    let models = spine::select(
        parsed.value(),
        &fsl_model_intake::ModelPackageInput::default(),
        fsl_semantics::model::accounting::ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("source model selection admits");
    spine::check(
        parsed.value(),
        spine::UnitCheckOptions::new(
            "agent-ix/producer-origin-fr276-sequences".to_owned(),
            models.value(),
            &spine::DependencyInput::default(),
            spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .expect("producer sequence/map/fold functions check")
    .into_value()
}

fn sequence(owner: &support::request_owner::RequestOwner) -> Value {
    sequence_values(owner, &[1, 1])
}

fn sequence_values(owner: &support::request_owner::RequestOwner, values: &[u64]) -> Value {
    let element = ValueType::Int(
        IntegerInterval::construct(
            Integer::zero(),
            Integer::from(3_u64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("authored integer interval admits"),
    );
    let collection = CollectionType::new(
        CollectionKind::Sequence,
        element,
        Some(filament_exact::CardinalityBound::new(1, 2).unwrap()),
    );
    filament_exact::form_collection(
        &collection,
        values
            .iter()
            .copied()
            .map(|value| Value::Integer(Integer::from(value)))
            .collect(),
        &owner.bounds,
        &owner.workspace,
    )
    .completed()
    .expect("source argument sequence admits")
}

#[trace("FR-276", "TC-098")]
#[test]
fn producer_sequence_map_and_fold_value_stops_keep_body_locations() {
    let checked_unit = checked_source();
    let checked = checked_unit.package();
    let args_owner = support::request_owner::RequestOwner::new();
    for (function, values, limits, expected) in [
        (
            "sequence_route",
            vec![0],
            filament_exact::ValueLimits {
                value_occurrences: 1,
                ..support::request_owner::test_value_limits()
            },
            filament_exact::LimitKind::ValueOccurrences,
        ),
        (
            "map_route",
            vec![1],
            filament_exact::ValueLimits {
                integer_bits: 1,
                ..support::request_owner::test_value_limits()
            },
            filament_exact::LimitKind::IntegerBits,
        ),
        (
            "fold_route",
            vec![1, 1],
            filament_exact::ValueLimits {
                integer_bits: 1,
                ..support::request_owner::test_value_limits()
            },
            filament_exact::LimitKind::IntegerBits,
        ),
    ] {
        let argument = sequence_values(&args_owner, &values);
        let narrow = support::request_owner::RequestOwner::with_limits(limits);
        let name =
            QualifiedName::unqualified(function.to_owned(), &narrow.bounds, &narrow.workspace)
                .expect("producer route name admits");
        let stopped = checked
            .call(
                &name,
                vec![argument
                    .checked_copy(&args_owner.bounds, &args_owner.workspace)
                    .expect("producer input copies under its owner")],
                &ObjectEnvironment::default(),
                &mut narrow.eval_context(),
            )
            .expect("bounded producer call enters its body");
        assert!(matches!(
            &stopped.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
                limit,
                ..
            })) if *limit == expected
        ));
        let location = stopped
            .location
            .as_ref()
            .expect("bounded producer keeps its source site");
        assert!(matches!(
            &location.origin,
            filament_semantic_value::location::ExpressionOwner::Body { function: body, .. }
                if body == function
        ));
    }
}

#[trace("FR-276", "TC-098")]
#[test]
fn producer_sequence_map_and_fold_cancellation_is_typed_and_retry_works() {
    let checked_unit = checked_source();
    let checked = checked_unit.package();
    let args_owner = support::request_owner::RequestOwner::new();
    let argument = sequence(&args_owner);
    for function in ["sequence_route", "map_route", "fold_route"] {
        let source_nodes = checked
            .resolved_graph()
            .nodes
            .iter()
            .filter(|node| {
                node.declaration.as_ref().is_some_and(|declaration| {
                    declaration
                        .qualified_name
                        .last()
                        .is_some_and(|part| &**part == function)
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(source_nodes.len(), 1, "one checked producer for {function}");
        assert!(matches!(
            &source_nodes[0].owner,
            Some(filament_contract_ir::CheckedNodeOwner::Source { identity, .. })
                if identity.as_ref() == "source:fr276-sequences.native"
        ));
        let name = QualifiedName::unqualified(
            function.to_owned(),
            &args_owner.bounds,
            &args_owner.workspace,
        )
        .unwrap();
        let cancelled = support::request_owner::RequestOwner::cancelled(CancelCause::Requested);
        let stopped = checked.call(
            &name,
            vec![argument
                .checked_copy(&args_owner.bounds, &args_owner.workspace)
                .expect("cancelled-call input copies under its owner")],
            &ObjectEnvironment::default(),
            &mut cancelled.eval_context(),
        );
        assert!(matches!(
            stopped,
            Err(filament_eval::CallFailure::Cancelled(
                CancelCause::Requested
            ))
        ));

        let retry = support::request_owner::RequestOwner::new();
        let completed = checked
            .call(
                &name,
                vec![argument
                    .checked_copy(&args_owner.bounds, &args_owner.workspace)
                    .expect("retry input copies under its owner")],
                &ObjectEnvironment::default(),
                &mut retry.eval_context(),
            )
            .expect("fresh request retries the same lexical operation");
        assert!(matches!(
            &completed.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(_))
        ));
        assert!(completed.location.is_none());
    }
}
