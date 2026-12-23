// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original exact and carried quantity conversions, with public outcomes.

#[path = "support/tc187_p9_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{
    Integer, LimitKind, Outcome, Rational, Refusal, SemanticStop, Stop, Value, ValueLimits,
};
use filament_semantic_value::loss::ValueLoss;
use ix_trace_rs::trace;

const EXTRA: &str = "unit inch : Distance = rational(127,5000) * m;
 dimension Temperature; unit K : Temperature = rational(1,1);
 unit degC : Temperature = rational(1,1) * K + rational(5463,20);
 unit u1 : Temperature = rational(1,1) * K + rational(10,1);
 unit u2 : Temperature = rational(1,1) * u1 + rational(-10,1);";
const FUNCTIONS: &str = "
 function inches using v(): Quantity<cm> pure { convert<Quantity<cm>>(1 inch) }
 function chain using v(): Quantity<u1> pure { convert<Quantity<u1>>(1 u2) }
 function decimalExact using v(): Quantity<m,Decimal[-100,100;2,2;exact]> pure { convert<Quantity<m,Decimal[-100,100;2,2;exact]>>(1 inch) }
 function decimalRounded using v(): Quantity<m,Decimal[-100,100;2,2;nearest-even]> pure { convert<Quantity<m,Decimal[-100,100;2,2;nearest-even]>>(1 inch) }
 function decimalOutside using v(): Quantity<m,Decimal[-2,2;0,0;exact]> pure { convert<Quantity<m,Decimal[-2,2;0,0;exact]>>(3 m) }
 function hugeScale using v(): Quantity<m,Decimal[0,1;0,4294967295;exact]> pure { convert<Quantity<m,Decimal[0,1;0,4294967295;exact]>>(1 m) }
 function integerExact using v(): Quantity<m,Int[-2,2]> pure { convert<Quantity<m,Int[-2,2]>>(1 inch) }
 function integerRounded using v(): Quantity<m,Int[-2,2;nearest-even]> pure { convert<Quantity<m,Int[-2,2;nearest-even]>>(1 inch) }
 function integerOutside using v(): Quantity<m,Int[-2,2]> pure { convert<Quantity<m,Int[-2,2]>>(3 m) }
";

fn bind(id: &str, inputs: &[&str], expected: &[&str]) {
    source::bind(id, inputs, expected);
}

fn owner(
    integer_bits: u64,
    decimal_digits: u64,
    unit_edges: u64,
) -> support::request_owner::RequestOwner {
    support::request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits,
        decimal_digits,
        unit_edges,
        value_occurrences: 2,
        ..support::request_owner::test_value_limits()
    })
}

fn observe(original: &source::Original, name: &str, owner: &support::request_owner::RequestOwner) {
    let evaluation = source::evaluate(original, name, false, owner);
    let FamilyOutcome::Evaluated(outcome) = &evaluation.outcome else {
        panic!("{name}: original value route {:?}", evaluation.outcome);
    };
    let unit = |name: &str| {
        original
            .units
            .declared_unit_id(original.keys[name].clone())
            .unwrap()
    };
    let rational = |numerator: i64, denominator: i64| {
        Rational::from_parts(
            &Integer::from(numerator),
            &Integer::from(denominator),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("expected conversion result admits")
    };
    match name {
        "inches" => {
            let Outcome::Completed(Value::Quantity(value)) = outcome else {
                panic!("{outcome:?}")
            };
            assert_eq!(value.magnitude(), &rational(127, 50));
            assert_eq!(value.unit(), &unit("cm"));
        }
        "chain" => {
            let Outcome::Completed(Value::Quantity(value)) = outcome else {
                panic!("{outcome:?}")
            };
            assert_eq!(value.magnitude(), &rational(-9, 1));
            assert_eq!(value.unit(), &unit("u1"));
        }
        "decimalExact" => assert!(matches!(
            outcome,
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::InexactConversion { .. }
            )))
        )),
        "decimalRounded" => {
            let Outcome::Completed(Value::Quantity(value)) = outcome else {
                panic!("{outcome:?}")
            };
            assert_eq!(value.magnitude(), &rational(3, 100));
            assert_eq!(value.unit(), &unit("m"));
            let [loss] = evaluation.losses.as_slice() else {
                panic!("rounded loss: {:?}", evaluation.losses)
            };
            assert!(
                matches!(&loss.loss, ValueLoss::Decimal(record) if record.rounded_coefficient() == &Integer::from(3_i64) && record.rounded_scale() == 2)
            );
            assert_eq!(
                &loss.location,
                original
                    .package
                    .package()
                    .checker_record()
                    .checked()
                    .functions()
                    .function_by_identity(
                        &original
                            .package
                            .package()
                            .checker_record()
                            .function_identity(name)
                            .unwrap()
                    )
                    .unwrap()
                    .body()
                    .location()
            );
        }
        "decimalOutside" => assert!(matches!(
            outcome,
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::DecimalOutOfDomain { .. }
            )))
        )),
        "integerExact" => assert!(matches!(
            outcome,
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::InexactConversion { .. }
            )))
        )),
        "integerRounded" => {
            let Outcome::Completed(Value::Quantity(value)) = outcome else {
                panic!("{outcome:?}")
            };
            assert_eq!(value.magnitude(), &rational(0, 1));
            assert_eq!(value.unit(), &unit("m"));
        }
        "integerOutside" => assert!(matches!(
            outcome,
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::IntegerOutOfDomain { .. }
            )))
        )),
        // The scale expansion ceiling is its own limit and is reached before
        // any digits are formed.
        "hugeScale" => assert!(matches!(
            outcome,
            Outcome::Stopped(Stop::ValueLimit {
                limit: LimitKind::ScaleExpansion,
                ..
            })
        )),
        other => panic!("unselected conversion {other}"),
    }
}

#[trace(
    "TC-106",
    "IT-019-SC-04",
    "FSpec-TC-187",
    "FSpec-FR-142-AC-1",
    "FSpec-FR-142-AC-3",
    "FSpec-FR-142-AC-5",
    "FSpec-FR-142-AC-7"
)]
#[test]
fn original_conversion_values_refusals_losses_and_sites_are_preserved() {
    bind("U15", &["L(15,0,2,1,9,1)"], &["127/50"]);
    bind("U16", &["L(15,5,1,1,6,1)"], &["unit.target-domain"]);
    bind("U17", &["L(2,1,0,1,2,0)"], &["membership"]);
    bind("U18", &["4294967295"], &["4294967296"]);
    bind("U26", &["1 u2"], &["-9 u1"]);
    bind("U29", &["[-2,2]"], &["unit.target-domain"]);
    let original = source::original_with(EXTRA, FUNCTIONS);
    for (name, bounds) in [
        ("inches", owner(256, 128, 8)),
        ("chain", owner(256, 128, 8)),
        ("decimalExact", owner(256, 128, 8)),
        ("decimalRounded", owner(256, 128, 8)),
        ("decimalOutside", owner(256, 128, 8)),
        ("hugeScale", owner(256, 64, 8)),
        ("integerExact", owner(256, 128, 8)),
        ("integerRounded", owner(256, 128, 8)),
        ("integerOutside", owner(256, 128, 8)),
    ] {
        observe(&original, name, &bounds);
    }
    let edge_limited = owner(256, 128, 1);
    let evaluation = source::evaluate(&original, "inches", false, &edge_limited);
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::UnitEdges,
            ..
        }))
    ));
}
