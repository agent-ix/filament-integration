// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original same-unit addition bodies and exact retention boundary.
#[path = "support/tc187_p9_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{Integer, Outcome, Rational, Value};
use ix_trace_rs::trace;

#[trace(
    "TC-106",
    "IT-019-SC-04",
    "FSpec-TC-187",
    "FSpec-FR-142-AC-1",
    "FSpec-FR-142-AC-7"
)]
#[test]
fn original_additions_retain_their_units_and_exact_unpaid_retention() {
    source::bind(
        "U19",
        &["2 m + 3 m", "L(4,0,0,2,5,1)", "L(4,0,0,2,4,1)"],
        &["`5 m`"],
    );
    source::bind(
        "U24",
        &["1 cm + 2 cm", "L(4,0,0,2,5,1)"],
        &["`3 cm`", "no `unit.edge`"],
    );
    let original = source::original(
        "function metre using v(): Quantity<m> pure { 2 m + 3 m }\nfunction centimetre using v(): Quantity<cm> pure { 1 cm + 2 cm }",
    );
    for (name, unit, expected) in [("metre", "m", 5_i64), ("centimetre", "cm", 3)] {
        let owner = support::request_owner::RequestOwner::new();
        let evaluation = source::evaluate(&original, name, false, &owner);
        assert!(evaluation.losses.is_empty());
        let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
            panic!("original quantity family");
        };
        let Outcome::Completed(Value::Quantity(actual)) = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(
            actual.magnitude(),
            &Rational::from_parts(
                &Integer::from(expected),
                &Integer::from(1_i64),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("expected integer magnitude admits")
        );
        assert_eq!(
            actual.unit(),
            &original
                .units
                .declared_unit_id(original.keys[unit].clone())
                .expect("source unit")
        );
        assert!(evaluation.location.is_none());
    }
}
