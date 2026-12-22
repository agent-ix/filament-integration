// SPDX-License-Identifier: AGPL-3.0-or-later
//! Direct checked-source evaluation of primitive and nominal equality routes.

mod request_owner {
    include!("request_owner.rs");
}
mod family_function_equality_source {
    include!("family_function_equality_source.rs");
}

use family_function_equality_source::{NAMES, SOURCE};
use filament_eval::{CallFailure, Evaluation, FamilyOutcome};
use filament_exact::{Integer, LimitKind, Outcome, Value, ValueLimits};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::checking::CheckingLimits;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::{QualifiedName, SourceIdentity};
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::PackageDeclarations,
    model::{intake::SelectedModels, object_environment::ObjectEnvironment},
};
use ix_trace_rs::trace;

fn checked(source: &str) -> CheckedPackage {
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        SourceIdentity::new("agent-ix", "function-equality"),
        "function-equality.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("original equality source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original equality forms");
    let checked = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "function-equality".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("original equality declarations assemble")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("original equality declarations check");
    CheckedPackage::link(checked)
}

fn call(
    package: &CheckedPackage,
    name: &str,
    arguments: Vec<Value>,
    owner: &request_owner::RequestOwner,
) -> Result<Evaluation, CallFailure> {
    let mut context = owner.eval_context();
    package.call(
        &QualifiedName::unqualified(name).expect("authored function name"),
        arguments,
        &ObjectEnvironment::default(),
        &mut context,
    )
}

fn constructor(package: &CheckedPackage, name: &str) -> Value {
    let result = call(
        package,
        name,
        Vec::new(),
        &request_owner::RequestOwner::new(),
    )
    .expect("source constructor call");
    assert!(result.location.is_none());
    assert!(result.losses.is_empty());
    let FamilyOutcome::Evaluated(Outcome::Completed(value)) = result.outcome else {
        panic!("constructor completes: {result:?}");
    };
    value
}

fn assert_equal(package: &CheckedPackage, name: &str, left: Value, right: Value, expected: bool) {
    let result = call(
        package,
        name,
        vec![left, right],
        &request_owner::RequestOwner::new(),
    )
    .expect("checked equality call");
    assert!(result.losses.is_empty());
    assert!(result.location.is_none());
    assert!(
        matches!(
            result.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(value))) if value == expected
        ),
        "{name}: expected {expected}: {:?}",
        result.outcome
    );
}

#[trace("TC-104", "IT-019-SC-05")]
#[test]
fn selected_equality_routes_preserve_values_refusals_and_sites() {
    assert_eq!(NAMES.len(), 12);
    let package = checked(SOURCE);
    for (name, samples) in [
        (
            "boolEqual",
            vec![
                (Value::Boolean(false), Value::Boolean(false), true),
                (Value::Boolean(false), Value::Boolean(true), false),
                (Value::Boolean(true), Value::Boolean(false), false),
                (Value::Boolean(true), Value::Boolean(true), true),
            ],
        ),
        (
            "boolNotEqual",
            vec![
                (Value::Boolean(false), Value::Boolean(false), false),
                (Value::Boolean(false), Value::Boolean(true), true),
                (Value::Boolean(true), Value::Boolean(false), true),
                (Value::Boolean(true), Value::Boolean(true), false),
            ],
        ),
        (
            "intEqual",
            vec![
                (
                    Value::Integer(Integer::from(3_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    true,
                ),
                (
                    Value::Integer(Integer::from(2_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    false,
                ),
                (
                    Value::Integer(Integer::from(4_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    false,
                ),
            ],
        ),
        (
            "intNotEqual",
            vec![
                (
                    Value::Integer(Integer::from(3_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    false,
                ),
                (
                    Value::Integer(Integer::from(2_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    true,
                ),
                (
                    Value::Integer(Integer::from(4_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    true,
                ),
            ],
        ),
    ] {
        for (left, right, expected) in samples {
            assert_equal(&package, name, left, right, expected);
        }
    }

    for (name, first, second, third, differs) in [
        ("pairEqual", "makePairA", "makePairB", None, false),
        ("pairNotEqual", "makePairA", "makePairB", None, true),
        ("flagEqual", "makeFlagA", "makeFlagB", None, false),
        ("flagNotEqual", "makeFlagA", "makeFlagB", None, true),
        ("choiceEqual", "makeChoiceA", "makeChoiceB", None, false),
        ("choiceNotEqual", "makeChoiceA", "makeChoiceB", None, true),
        (
            "payloadChoiceEqual",
            "makePayloadChoiceA",
            "makePayloadChoiceB",
            Some("makePayloadChoiceC"),
            false,
        ),
        (
            "payloadChoiceNotEqual",
            "makePayloadChoiceA",
            "makePayloadChoiceB",
            Some("makePayloadChoiceC"),
            true,
        ),
    ] {
        let left = constructor(&package, first);
        let right = constructor(&package, second);
        assert_equal(&package, name, left.clone(), left, !differs);
        assert_equal(&package, name, constructor(&package, first), right, differs);
        if let Some(third) = third {
            let third = constructor(&package, third);
            assert_equal(&package, name, constructor(&package, first), third, differs);
        }
    }

    let bool_owner = request_owner::RequestOwner::with_limits(ValueLimits {
        value_occurrences: 0,
        ..request_owner::test_value_limits()
    });
    let bounded = call(
        &package,
        "boolEqual",
        vec![Value::Boolean(true), Value::Boolean(true)],
        &bool_owner,
    )
    .expect("bounded equality returns typed evaluation");
    assert!(matches!(
        bounded.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::ValueOccurrences,
            ..
        }))
    ));
    assert!(bounded.location.is_some());

    for (name, args, expected) in [
        (
            "boolEqual",
            vec![Value::Boolean(true)],
            InputRefusal::Arity {
                declared: 2,
                supplied: 1,
            },
        ),
        (
            "boolEqual",
            vec![Value::Integer(Integer::one()), Value::Boolean(true)],
            InputRefusal::WrongValueKind { parameter: 0 },
        ),
        (
            "intEqual",
            vec![
                Value::Integer(Integer::from(10_i64)),
                Value::Integer(Integer::one()),
            ],
            InputRefusal::WrongValueKind { parameter: 0 },
        ),
    ] {
        assert!(matches!(
            call(&package, name, args, &request_owner::RequestOwner::new()),
            Err(CallFailure::Input(actual)) if actual == expected
        ));
    }
    println!(
        "SC05 function equality: direct checked-source values, source refusals, typed size stop"
    );
}
