// SPDX-License-Identifier: AGPL-3.0-or-later
//! Direct checked-source observation of one caller-owned function route.

mod request_owner {
    include!("request_owner.rs");
}

use filament_eval::{CallFailure, Evaluation, FamilyOutcome};
use filament_exact::{Integer, LimitKind, Outcome, Value, ValueLimits};
use filament_semantic_value::checking::CheckingLimits;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::{QualifiedName, SourceIdentity};
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::PackageDeclarations,
    model::{intake::SelectedModels, object_environment::ObjectEnvironment},
};
const SOURCE: &str = __AUTHORED_SOURCE__;

fn checked(source: &str) -> CheckedPackage {
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        SourceIdentity::new("agent-ix", "oracle-function"),
        "oracle-function.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("original function source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original function forms");
    let checked = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "oracle-function".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("original function declarations assemble")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("original function checks");
    CheckedPackage::link(checked)
}

fn call(
    package: &CheckedPackage,
    arguments: Vec<Value>,
    owner: &request_owner::RequestOwner,
) -> Result<Evaluation, CallFailure> {
    let mut context = owner.eval_context();
    package.call(
        &QualifiedName::unqualified("combine").expect("combine is an identifier"),
        arguments,
        &ObjectEnvironment::default(),
        &mut context,
    )
}

#[test]
fn actual_function_and_fresh_fsl_session_agree() {
    let package = checked(SOURCE);
    let arguments = || {
        vec![
            Value::Integer(Integer::from(4_i64)),
            Value::Integer(Integer::from(3_i64)),
        ]
    };
    let healthy = call(&package, arguments(), &request_owner::RequestOwner::new())
        .expect("checked source call");
    assert!(matches!(
        healthy.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref value)))
            if value == &Integer::from(7_i64)
    ));
    assert!(healthy.location.is_none());
    assert!(healthy.losses.is_empty());

    let bounded_owner = request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits: 2,
        ..request_owner::test_value_limits()
    });
    let bounded = call(&package, arguments(), &bounded_owner).expect("bounded typed call");
    assert!(matches!(
        bounded.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }))
    ));
    let location = bounded
        .location
        .expect("bounded result carries source location");
    assert!(matches!(
        location.origin,
        filament_semantic_value::location::ExpressionOwner::Body { ref function, index: 0 }
            if function == "combine"
    ));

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
        assert!(matches!(
            call(&package, arguments, &request_owner::RequestOwner::new()),
            Err(CallFailure::Input(actual)) if actual == expected
        ));
    }
    println!(
        "whole-function-envelope: direct checked call, typed size stop, source input refusals"
    );
}
