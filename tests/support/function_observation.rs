// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integration-owned native caller of the actual exported generated function.
mod family_function_selection {
    include!("family_function_selection.rs");
}

use family_function_selection::declared;

use fsl_replay::{
    acquire_checked_closure, ApplicationEnvironment, CompileUnit, DependencyInput, LibraryName,
    ReplayLimits, SourceIdentity, StageLimits,
};
use filament_contract_codegen::{checked_function_key, CheckedFunctionError, CheckedFunctionSource};
use filament_contract_model::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm,
};
use filament_eval::{CallFailure, Evaluation, FamilyOutcome, FamilyResult};
use filament_exact::{Integer, LimitKind, Meter, Outcome, ScalarLimits, Value};
use filament_semantic_value::location::ExpressionOwner;
use filament_semantic_value::object_closure::ObjectClosure;
const SOURCE: &str = __AUTHORED_SOURCE__;

fn assert_same_call(
    authority: &Result<Evaluation, CallFailure>,
    actual: &Result<Evaluation, CallFailure>,
) {
    match (authority, actual) {
        (Err(expected), Err(actual)) => assert_eq!(expected, actual),
        (Ok(expected), Ok(actual)) => {
            assert_eq!(
                expected.location, actual.location,
                "complete result location"
            );
            assert_eq!(expected.losses, actual.losses, "ordered located losses");
            match (&expected.outcome, &actual.outcome) {
                (FamilyOutcome::Evaluated(expected), FamilyOutcome::Evaluated(actual)) => match (expected, actual) {
                    (Outcome::Completed(Value::Integer(expected)), Outcome::Completed(Value::Integer(actual))) => assert_eq!(expected, actual),
                    (Outcome::Undefined(expected), Outcome::Undefined(actual)) => assert_eq!(expected, actual),
                    (Outcome::Refused(expected), Outcome::Refused(actual)) => assert_eq!(expected, actual),
                    (Outcome::Incomplete(expected), Outcome::Incomplete(actual)) => assert_eq!(expected, actual),
                    _ => panic!("combine must return the same Integer or exact stop: {expected:?} versus {actual:?}"),
                },
                (
                    FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(expected)),
                    FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(actual)),
                ) => {
                    assert_eq!(expected.catalog_code(), actual.catalog_code());
                    assert_eq!(
                        expected.catalog_code().prefix(),
                        actual.catalog_code().prefix()
                    );
                    assert_eq!(expected.catalog_fields(), actual.catalog_fields());
                }
                (
                    FamilyOutcome::FamilyEvaluated(FamilyResult::Undefined(expected)),
                    FamilyOutcome::FamilyEvaluated(FamilyResult::Undefined(actual)),
                ) => {
                    assert_eq!(expected.undefined_record(), actual.undefined_record());
                    assert_eq!(expected.catalog_prefix(), actual.catalog_prefix());
                }
                _ => panic!("different complete outcome variants: {expected:?} versus {actual:?}"),
            }
        }
        _ => panic!("different call dispositions: {authority:?} versus {actual:?}"),
    }
}

fn assert_required_terminal(
    name: &str,
    result: &Result<Evaluation, CallFailure>,
    meter: &Meter,
    work: u64,
) {
    let evaluated = result
        .as_ref()
        .expect("each required call returns an evaluation");
    assert!(
        evaluated.losses.is_empty(),
        "{name}: combine has no located losses"
    );
    match work {
        0 | 1 => {
            let location = evaluated
                .location
                .as_ref()
                .expect("the stopped result has its checked body location");
            assert!(
                matches!(&location.origin, ExpressionOwner::Body { function, index: 0 } if function == "combine"),
                "{name}: checked body origin"
            );
            assert_eq!(location.depth(), 0, "{name}: body depth");
            assert_eq!(location.last_index(), None, "{name}: body last index");
            let point = if work == 0 {
                filament_exact::ChargePoint::FunctionCall
            } else {
                filament_exact::ChargePoint::IntegerArithmeticOperands
            };
            assert!(
                matches!(&evaluated.outcome, FamilyOutcome::Evaluated(Outcome::Incomplete(record)) if record.limit_kind == LimitKind::WorkUnits && record.limit == work && record.consumed == work && record.next_charge == Integer::from(1_u64) && record.charge_point == point),
                "{name}: exact required denial at work={work}: {evaluated:?}"
            );
            let expected_points = if work == 0 {
                vec![]
            } else {
                vec![filament_exact::ChargePoint::FunctionCall]
            };
            assert_eq!(
                meter
                    .admitted_charges()
                    .iter()
                    .map(|charge| charge.point)
                    .collect::<Vec<_>>(),
                expected_points,
                "{name}: exact admitted prefix"
            );
            for kind in LimitKind::ALL {
                let expected = if kind == LimitKind::WorkUnits {
                    work
                } else {
                    0
                };
                assert_eq!(
                    meter.consumed(kind),
                    expected,
                    "{name}: denied counter {kind:?}"
                );
            }
        }
        1024 => {
            assert!(
                matches!(&evaluated.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value))) if value == &Integer::from(7_i64)),
                "{name}: required complete Integer 7: {evaluated:?}"
            );
            assert!(
                evaluated.location.is_none(),
                "{name}: completed result has no location"
            );
        }
        _ => panic!("unselected combine work limit {work}"),
    }
}

#[test]
fn actual_function_and_fresh_fsl_session_agree() {
    let dependencies = DependencyInput::default();
    // This authority is a fresh acquisition; it does not reuse a generated
    // prepared body, expected label, serialized output or manually charged call.
    let acquired = acquire_checked_closure(
        CompileUnit {
            source: SourceIdentity::new("agent-ix", "oracle-function"),
            package_name: "oracle-function".to_owned(),
            path: "oracle-function.native",
            bytes: SOURCE.as_bytes(),
        },
        &fsl_replay::ModelPackageInput::new(),
        &dependencies,
        StageLimits::default(),
        ReplayLimits::default(),
    )
    .unwrap();
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    let CheckedPackageV2ReadResult::Admitted(package) = CheckedPackageV2::read(
        acquired.package().package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) else {
        panic!("same exact source admits");
    };
    let function = declared(&package, "combine");
    let key = checked_function_key(&package, &function).unwrap();
    let owner = LibraryName::new(package.name().to_owned()).unwrap();
    let handle = acquired.handle();
    let selection = handle.lookup_callable(&owner, &key).unwrap();
    for work in [1024, 0, 1] {
        let limits = ScalarLimits {
            integer_bits: 1024,
            decimal_digits: 1024,
            scale_expansion: 1024,
            text_input_bytes: 1024,
            text_scalars: 1024,
            normalized_scalars: 1024,
            unit_edges: 1024,
            value_occurrences: 1024,
            work_units: work,
            result_units: 1024,
            projection_bytes: 1024,
        };
        let arguments = vec![
            Value::Integer(Integer::from(4_i64)),
            Value::Integer(Integer::from(3_i64)),
        ];
        if work == 1024 {
            // This is another valid source with the same authored name and
            // operands. Its subtraction body cannot stand in for the selected
            // admitted addition claim. A failed authentication must leave the
            // healthy original invocation below unaffected.
            let other_source = SOURCE.replace("left + right", "left - right");
            assert_ne!(other_source, SOURCE);
            let mut refused_meter = Meter::new(limits);
            let refused = filament_exact_function_oracles::__GENERATED_SYMBOL__(
                CheckedFunctionSource {
                    source: SourceIdentity::new("agent-ix", "oracle-function"),
                    path: "oracle-function.native",
                    bytes: other_source.as_bytes(),
                    packages: &[],
                    dependencies: &dependencies,
                    limits: StageLimits::default(),
                    replay_limits: ReplayLimits::default(),
                    body_resources: Default::default(),
                },
                &package,
                &package,
                arguments.clone(),
                ObjectClosure::default(),
                &mut refused_meter,
            );
            assert!(
                matches!(refused, Err(CheckedFunctionError::OwnerIdentityMismatch)),
                "foreign source must retain the typed owner boundary: {refused:?}"
            );
            assert!(refused_meter.admitted_charges().is_empty());
            for kind in LimitKind::ALL {
                assert_eq!(
                    refused_meter.consumed(kind),
                    0,
                    "source refusal counter {kind:?}"
                );
            }
        }
        let mut authority_meter = Meter::new(limits);
        let mut registry = handle.registry();
        let environment = ApplicationEnvironment::new(ObjectClosure::default());
        let authority = registry
            .begin_call_default(
                &selection,
                arguments.clone(),
                &environment,
                &mut authority_meter,
            )
            .unwrap()
            .run();
        let mut generated_meter = Meter::new(limits);
        let actual = filament_exact_function_oracles::__GENERATED_SYMBOL__(
            CheckedFunctionSource {
                source: SourceIdentity::new("agent-ix", "oracle-function"),
                path: "oracle-function.native",
                bytes: SOURCE.as_bytes(),
                packages: &[],
                dependencies: &dependencies,
                limits: StageLimits::default(),
                replay_limits: ReplayLimits::default(),
                body_resources: Default::default(),
            },
            &package,
            &package,
            arguments,
            ObjectClosure::default(),
            &mut generated_meter,
        )
        .expect("genuine source/environment authentication");
        // Compare every Evaluation field and CallFailure variant, complete
        // located losses and outcomes, then ordered charges and every counter.
        // Both meters have exactly the same original global allowance.
        eprintln!("whole call work={work}: authority={authority:?}; actual={actual:?}; authority charges={:?}; actual charges={:?}; authority counters={:?}; actual counters={:?}", authority_meter.admitted_charges(),generated_meter.admitted_charges(),LimitKind::ALL.map(|kind|(kind,authority_meter.consumed(kind))),LimitKind::ALL.map(|kind|(kind,generated_meter.consumed(kind))));
        assert_same_call(&authority, &actual);
        for (name, result, meter) in [
            ("authority", &authority, &authority_meter),
            ("generated", &actual, &generated_meter),
        ] {
            assert_required_terminal(name, result, meter, work);
        }
        assert_eq!(
            authority_meter.admitted_charges(),
            generated_meter.admitted_charges(),
            "ordered charges at work={work}"
        );
        for kind in LimitKind::ALL {
            assert_eq!(
                authority_meter.consumed(kind),
                generated_meter.consumed(kind),
                "counter {kind:?} at work={work}"
            );
        }
    }
    println!("IT019_OBSERVATION whole-function-envelope: 3 exact comparisons");
}
