// SPDX-License-Identifier: AGPL-3.0-or-later
//! Public TC-187 integer-power values and typed value-limit refusals.

#[path = "support/tc187_p9_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{Integer, LimitKind, Outcome, Rational, SemanticStop, Stop, Undefined, Value};
use ix_trace_rs::trace;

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

    let negative =
        source::original("function negative_power using v(): Boolean pure { 0 m ^ -1 = 0 m ^ -1 }");
    let owner = support::request_owner::RequestOwner::new();
    let evaluation = source::evaluate(&negative, "negative_power", true, &owner);
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero,
        ))))
    ));
}
