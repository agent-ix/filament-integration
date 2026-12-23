// SPDX-License-Identifier: AGPL-3.0-or-later
//! Public TC-187 integer-power values and typed value-limit refusals.

#[path = "support/tc187_p9_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;

use filament_eval::FamilyOutcome;
use filament_exact::{Integer, LimitKind, Outcome, Rational, SemanticStop, Stop, Undefined, Value};
use filament_semantic_value::checking::{CheckMode, CheckingLimits};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_semantics::model::object_environment::ObjectEnvironment;
use ix_trace_rs::trace;

/// Evaluate the left child of an authored equality under `CheckMode::Kernel`.
fn evaluate_cut(expression: &str) -> filament_eval::Evaluation {
    let functions = format!("function observe using v(): Boolean pure {{ {expression} }}");
    let text = source::source_text("", &functions);
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "quantity-operations"),
        "quantity-operations.native",
        text.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("power source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let forms = fsl_forms::build_unit(&parsed).expect("power source forms");
    let body = forms
        .forms()
        .iter()
        .find_map(|form| match form.form() {
            fsl_forms::DeclarationForm::Function(f) => Some(f.body.clone()),
            _ => None,
        })
        .expect("authored body");
    let children = body.root().children();
    let [left, _] = children.as_slice() else {
        panic!("authored equality children");
    };
    let left = body
        .cut(left.id(), &BTreeMap::new())
        .expect("the left power is a complete subtree");
    let original = source::original("");
    let package = original.package.package();
    let checked = package
        .checker_record()
        .check_expression(
            Vec::new(),
            &left,
            None,
            CheckMode::Kernel,
            CheckingLimits::default(),
        )
        .expect("power expression checks in kernel mode");
    let owner = support::request_owner::RequestOwner::new();
    let mut context = owner.eval_context();
    package
        .evaluate(
            &checked,
            Vec::new(),
            &ObjectEnvironment::default(),
            &mut context,
        )
        .expect("checked power expression evaluates")
}

#[trace("FSpec-TC-187", "FSpec-FR-142")]
#[test]
fn public_u13_power_refuses_before_an_unbounded_result_is_constructed() {
    let original = source::original(
        "function huge_power using v(): Boolean pure { 2 m ^ 18446744073709551616 = 2 m ^ 18446744073709551616 }",
    );
    let limits = filament_exact::ValueLimits {
        integer_bits: 64,
        ..support::request_owner::test_value_limits()
    };
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    let evaluation = source::evaluate(&original, "huge_power", true, &owner);
    assert!(evaluation.losses.is_empty());
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 64,
            ..
        }))
    ));
}

#[trace("FSpec-TC-187", "FSpec-FR-142")]
#[test]
fn public_u21_zero_power_is_one_and_negative_power_is_undefined() {
    let zero =
        source::original("function zero_power using v(): Boolean pure { 0 m ^ 0 = 0 m ^ 0 }");
    let owner = support::request_owner::RequestOwner::new();
    let evaluation = source::evaluate(&zero, "zero_power", true, &owner);
    let FamilyOutcome::Evaluated(Outcome::Completed(Value::Quantity(quantity))) =
        evaluation.outcome
    else {
        panic!("zero power: {:?}", evaluation.outcome);
    };
    assert_eq!(
        quantity.magnitude(),
        &Rational::from_parts(
            &Integer::from(1_i64),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("one admits")
    );
    assert!(
        quantity
            .unit()
            .compound_terms()
            .is_some_and(|terms| terms.is_empty())
    );

    // Cut from a source equality and checked in kernel mode, the power has no
    // total-function obligation and evaluates to undefined.
    let evaluation = evaluate_cut("0 m ^ -1 = 0 m ^ -1");
    assert!(evaluation.losses.is_empty());
    assert!(
        matches!(
            evaluation.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                Undefined::DivisionByZero
            ))))
        ),
        "0 m ^ -1 is undefined: {:?}",
        evaluation.outcome
    );

    // A total function over the same power is refused: the checker cannot prove
    // the divisor nonzero (FR-093).
    let refusal =
        source::refusal("function negative_power using v(): Boolean pure { 0 m ^ -1 = 0 m ^ -1 }");
    assert!(refusal.contains("Unproved(Nonzero)"), "{refusal}");
}
