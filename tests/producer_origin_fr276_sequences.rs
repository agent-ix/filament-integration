// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-276 producer-origin sequence, map and fold cancellation/retry evidence.

mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{
    CancelCause, CollectionKind, CollectionType, Integer, IntegerInterval, Outcome, Stop, Value,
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
function map_route using v(s: Sequence<Small>[1, 2]): Sequence<Small>[1, 2] pure { map(x in s: x) }\n\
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
        vec![
            Value::Integer(Integer::zero()),
            Value::Integer(Integer::one()),
        ],
        &owner.bounds,
        &owner.workspace,
    )
    .completed()
    .expect("source argument sequence admits")
}

#[trace("FR-276", "TC-098")]
#[test]
fn producer_sequence_map_and_fold_stops_keep_source_sites_and_retry_lexically() {
    let checked_unit = checked_source();
    let checked = checked_unit.package();
    let args_owner = support::request_owner::RequestOwner::new();
    let argument = sequence(&args_owner);
    for function in ["sequence_route", "map_route", "fold_route"] {
        let name = QualifiedName::unqualified(
            function.to_owned(),
            &args_owner.bounds,
            &args_owner.workspace,
        )
        .unwrap();
        let cancelled = support::request_owner::RequestOwner::cancelled(CancelCause::Requested);
        let stopped = checked
            .call(
                &name,
                vec![
                    argument
                        .checked_copy(&args_owner.bounds, &args_owner.workspace)
                        .expect("cancelled-call input copies under its owner"),
                ],
                &ObjectEnvironment::default(),
                &mut cancelled.eval_context(),
            )
            .expect("cancelled producer call returns an evaluation");
        assert!(matches!(
            &stopped.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled {
                cause: CancelCause::Requested
            }))
        ));
        let location = stopped
            .location
            .as_ref()
            .expect("cancelled sequence operation retains its source site");
        assert!(matches!(
            &location.origin,
            filament_semantic_value::location::ExpressionOwner::Body { function: body, .. }
                if body == function
        ));

        let retry = support::request_owner::RequestOwner::new();
        let completed = checked
            .call(
                &name,
                vec![
                    argument
                        .checked_copy(&args_owner.bounds, &args_owner.workspace)
                        .expect("retry input copies under its owner"),
                ],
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
