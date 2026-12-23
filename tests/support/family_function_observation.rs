// SPDX-License-Identifier: AGPL-3.0-or-later
//! Selected function rows through one caller-owned bounded FSL route.

mod request_owner {
    include!("request_owner.rs");
}

use filament_eval::{CallFailure, Evaluation, FamilyOutcome};
use filament_exact::{Integer, LimitKind, Outcome, Value, ValueLimits};
use filament_semantic_value::checking::CheckingLimits;
use filament_semantic_value::object_closure::ObjectClosure;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::{QualifiedName, SourceIdentity};
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::PackageDeclarations,
    model::{intake::SelectedModels, object_environment::ObjectEnvironment},
};
use ix_trace_rs::trace;

const SOURCE: &str = __AUTHORED_SOURCE__;

fn checked(source: &str) -> CheckedPackage {
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        SourceIdentity::new("agent-ix", "family-functions"),
        "family-functions.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("original family source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original family forms");
    let checked = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "family-functions".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("original family declarations assemble")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("original family declarations check");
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

fn assert_integer(result: &Evaluation, expected: i64) {
    assert!(result.losses.is_empty());
    assert!(result.location.is_none());
    assert!(
        matches!(
            &result.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value)))
                if value == &Integer::from(expected)
        ),
        "expected Integer {expected}, got {:?}",
        result.outcome
    );
}

#[trace("TC-103", "IT-019-SC-05")]
#[test]
fn selected_operations_and_boundaries_match_checked_source_routes() {
    let package = checked(SOURCE);
    let mut calls = 0;
    let mut input_refusals = 0;
    for (name, samples) in [
        ("difference", vec![(4_i64, 3_i64, 1_i64)]),
        ("product", vec![(4_i64, 3_i64, 12_i64), (4, 7, 28)]),
        ("relay", vec![(4_i64, 3_i64, 1_i64)]),
    ] {
        for (left, right, expected) in samples {
            let owner = request_owner::RequestOwner::new();
            let result = call(
                &package,
                name,
                vec![
                    Value::Integer(Integer::from(left)),
                    Value::Integer(Integer::from(right)),
                ],
                &owner,
            )
            .expect("checked source call completes");
            assert_integer(&result, expected);
            calls += 1;
        }
        for (arguments, expected) in [
            (
                vec![Value::Integer(Integer::one())],
                filament_semantic_value::call::InputRefusal::Arity {
                    declared: 2,
                    supplied: 1,
                },
            ),
            (
                vec![
                    Value::Integer(Integer::from(4_i64)),
                    Value::Integer(Integer::from(3_i64)),
                    Value::Integer(Integer::one()),
                ],
                filament_semantic_value::call::InputRefusal::Arity {
                    declared: 2,
                    supplied: 3,
                },
            ),
            (
                vec![Value::Boolean(true), Value::Integer(Integer::one())],
                filament_semantic_value::call::InputRefusal::WrongValueKind { parameter: 0 },
            ),
            (
                vec![Value::Boolean(true)],
                filament_semantic_value::call::InputRefusal::WrongValueKind { parameter: 0 },
            ),
        ] {
            let owner = request_owner::RequestOwner::new();
            assert!(matches!(
                call(&package, name, arguments, &owner),
                Err(CallFailure::Input(actual)) if actual == expected
            ));
            input_refusals += 1;
        }
    }

    let bounded = request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits: 3,
        ..request_owner::test_value_limits()
    });
    let stopped = call(
        &package,
        "product",
        vec![
            Value::Integer(Integer::from(4_i64)),
            Value::Integer(Integer::from(7_i64)),
        ],
        &bounded,
    )
    .expect("bounded call returns a typed evaluation");
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }))
    ));
    assert!(
        stopped.location.is_some(),
        "bounded result retains its source site"
    );

    // Exercise the same three requested declaration names against an
    // independently checked source owner that does not declare them. The
    // direct checked-source route reports a typed missing-declaration input
    // refusal before it can enter any body.
    let foreign = checked(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function unrelated using v(left: Int[0,9], right: Int[0,9]): Integer pure { left + right }\n",
    );
    let mut owner_refusals = 0;
    for name in ["difference", "product", "relay"] {
        let owner = request_owner::RequestOwner::new();
        assert!(matches!(
            call(
                &foreign,
                name,
                vec![Value::Integer(Integer::one()), Value::Integer(Integer::one())],
                &owner,
            ),
            Err(CallFailure::Input(
                filament_semantic_value::call::InputRefusal::UnknownFunction(actual)
            )) if actual == name
        ));
        owner_refusals += 1;
    }
    println!(
        "SC05 function rows: {calls} checked calls, {input_refusals} input refusals, {owner_refusals} owner refusals"
    );
}
