// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original parameterized Decimal operations evaluated through checked FSL.

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;
use filament_eval::FamilyOutcome;
use filament_exact::{Decimal, Integer, Outcome, Value};
use filament_semantic_value::loss::ValueLoss;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use ix_trace_rs::trace;

#[derive(Clone, Copy)]
enum Expected {
    Decimal(i64, u32),
    Boolean(bool),
    Refused,
}
struct Case {
    args: &'static [(i64, u32)],
    expected: Expected,
}
struct Row {
    name: &'static str,
    expr: &'static str,
    params: &'static str,
    result: &'static str,
    cases: &'static [Case],
}
const fn v(args: &'static [(i64, u32)], c: i64, s: u32) -> Case {
    Case {
        args,
        expected: Expected::Decimal(c, s),
    }
}
const fn b(args: &'static [(i64, u32)], x: bool) -> Case {
    Case {
        args,
        expected: Expected::Boolean(x),
    }
}
const fn refused(args: &'static [(i64, u32)]) -> Case {
    Case {
        args,
        expected: Expected::Refused,
    }
}
const WIDE: &str = "Decimal[-1000,1000;0,2;exact]";
// Endpoints bound the coefficient, so operands near 1000 at scale two need a wider one.
const PAIR: &str = "left: Decimal[-100000,100000;0,2;exact], right: Decimal[-100000,100000;0,2;exact]";
const ROUND: &str = "operand: Decimal[-25,25;1,1;exact]";
const ROWS: &[Row] = &[
    Row {
        name: "dadd",
        expr: "left + right",
        params: PAIR,
        result: WIDE,
        cases: &[
            v(&[(150, 2), (225, 2)], 375, 2),
            v(&[(99999, 2), (1, 2)], 100000, 2),
            refused(&[(99999, 2), (2, 2)]),
            refused(&[(-99999, 2), (-2, 2)]),
        ],
    },
    Row {
        name: "dsub",
        expr: "left - right",
        params: PAIR,
        result: WIDE,
        cases: &[
            v(&[(150, 2), (225, 2)], -75, 2),
            v(&[(-99999, 2), (1, 2)], -100000, 2),
            refused(&[(-99999, 2), (2, 2)]),
        ],
    },
    Row {
        name: "dmul",
        expr: "left * right",
        params: PAIR,
        result: WIDE,
        cases: &[
            v(&[(150, 2), (200, 2)], 300, 2),
            v(&[(1000, 0), (1, 0)], 100000, 2),
            refused(&[(1000, 0), (2, 0)]),
        ],
    },
    Row {
        name: "dneg",
        expr: "-operand",
        params: "operand: Decimal[-1000,1000;0,2;exact]",
        result: WIDE,
        cases: &[v(&[(150, 2)], -150, 2), v(&[(-100000, 2)], 100000, 2)],
    },
    Row {
        name: "ddivRounded",
        expr: "decimal(1200,3) / decimal(7,0)",
        params: "",
        result: "Decimal[-1000,1000;0,1;nearest-even]",
        cases: &[v(&[(1200, 3), (7, 0)], 2, 1)],
    },
    Row {
        name: "ddivExact",
        expr: "decimal(1,0) / decimal(4,0)",
        params: "",
        result: "Decimal[-1000,1000;0,2;nearest-even]",
        cases: &[v(&[(1, 0), (4, 0)], 25, 2)],
    },
    Row {
        name: "ddivOutOfDomain",
        expr: "decimal(1000,0) / decimal(1,3)",
        params: "",
        result: "Decimal[-1000,1000;0,3;nearest-even]",
        cases: &[refused(&[(1000, 0), (1, 3)])],
    },
    Row {
        name: "dless",
        expr: "left < right",
        params: PAIR,
        result: "Boolean",
        cases: &[
            b(&[(15, 1), (150, 2)], false),
            b(&[(149, 2), (15, 1)], true),
            b(&[(150, 2), (149, 2)], false),
        ],
    },
    Row {
        name: "dlessOrEqual",
        expr: "left <= right",
        params: PAIR,
        result: "Boolean",
        cases: &[
            b(&[(15, 1), (150, 2)], true),
            b(&[(149, 2), (15, 1)], true),
            b(&[(150, 2), (149, 2)], false),
        ],
    },
    Row {
        name: "dgreater",
        expr: "left > right",
        params: PAIR,
        result: "Boolean",
        cases: &[
            b(&[(15, 1), (150, 2)], false),
            b(&[(149, 2), (15, 1)], false),
            b(&[(150, 2), (149, 2)], true),
        ],
    },
    Row {
        name: "dgreaterOrEqual",
        expr: "left >= right",
        params: PAIR,
        result: "Boolean",
        cases: &[
            b(&[(15, 1), (150, 2)], true),
            b(&[(149, 2), (15, 1)], false),
            b(&[(150, 2), (149, 2)], true),
        ],
    },
    Row {
        name: "roundTowardZero",
        expr: "convert<Decimal[-9,9;0,0;toward-zero]>(operand)",
        params: ROUND,
        result: "Decimal[-9,9;0,0;toward-zero]",
        cases: &[v(&[(25, 1)], 2, 0), v(&[(-25, 1)], -2, 0)],
    },
    Row {
        name: "roundTowardPositive",
        expr: "convert<Decimal[-9,9;0,0;toward-positive]>(operand)",
        params: ROUND,
        result: "Decimal[-9,9;0,0;toward-positive]",
        cases: &[v(&[(25, 1)], 3, 0), v(&[(-25, 1)], -2, 0)],
    },
    Row {
        name: "roundTowardNegative",
        expr: "convert<Decimal[-9,9;0,0;toward-negative]>(operand)",
        params: ROUND,
        result: "Decimal[-9,9;0,0;toward-negative]",
        cases: &[v(&[(25, 1)], 2, 0), v(&[(-25, 1)], -3, 0)],
    },
    Row {
        name: "roundNearestEven",
        expr: "convert<Decimal[-9,9;0,0;nearest-even]>(operand)",
        params: ROUND,
        result: "Decimal[-9,9;0,0;nearest-even]",
        cases: &[v(&[(25, 1)], 2, 0), v(&[(-25, 1)], -2, 0)],
    },
    Row {
        name: "roundNearestAway",
        expr: "convert<Decimal[-9,9;0,0;nearest-away]>(operand)",
        params: ROUND,
        result: "Decimal[-9,9;0,0;nearest-away]",
        cases: &[v(&[(25, 1)], 3, 0), v(&[(-25, 1)], -3, 0)],
    },
    Row {
        name: "roundExact",
        expr: "convert<Decimal[-9,9;0,0;exact]>(operand)",
        params: ROUND,
        result: "Decimal[-9,9;0,0;exact]",
        cases: &[refused(&[(25, 1)]), refused(&[(-25, 1)])],
    },
];

fn decimal(c: i64, s: u32, owner: &support::request_owner::RequestOwner) -> Decimal {
    Decimal::from_coefficient(Integer::from(c), s, &owner.bounds, &owner.workspace)
        .expect("authored Decimal fits request owner")
}
fn has_rounding_loss(name: &str, expected: Expected) -> bool {
    matches!(expected, Expected::Decimal(..))
        && (name.starts_with("round") || name == "ddivRounded")
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn original_decimal_operations_agree_with_checked_fsl_results() {
    let mut source = String::from(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n",
    );
    for row in ROWS {
        source.push_str(&format!(
            "function {} using v({}): {} pure {{ {} }}\n",
            row.name, row.params, row.result, row.expr
        ));
    }
    let checked = family_checked_source::checked(&source);
    let authority = checked.package();
    for row in ROWS {
        for case in row.cases {
            let owner = support::request_owner::RequestOwner::new();
            let args = if row.params.is_empty() {
                Vec::new()
            } else {
                case.args
                    .iter()
                    .map(|(c, s)| Value::Decimal(decimal(*c, *s, &owner)))
                    .collect()
            };
            let evaluation = authority
                .call(
                    &QualifiedName::unqualified(
                        row.name.to_owned(),
                        &owner.bounds,
                        &owner.workspace,
                    )
                    .expect("function name"),
                    args,
                    &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                    &mut owner.eval_context(),
                )
                .unwrap_or_else(|refusal| {
                    panic!(
                        "checked Decimal route {} {:?}: {refusal:?}",
                        row.name, case.args
                    )
                });
            match (&evaluation.outcome, case.expected) {
                (
                    FamilyOutcome::Evaluated(Outcome::Completed(Value::Decimal(actual))),
                    Expected::Decimal(c, s),
                ) => assert_eq!(
                    actual.representation(),
                    decimal(c, s, &owner).representation(),
                    "{} {:?}",
                    row.name,
                    case.args
                ),
                (
                    FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual))),
                    Expected::Boolean(expected),
                ) => assert_eq!(*actual, expected, "{} {:?}", row.name, case.args),
                (FamilyOutcome::Evaluated(Outcome::Stopped(_)), Expected::Refused) => {}
                (other, _) => panic!("{} {:?} unexpected result: {other:?}", row.name, case.args),
            }
            let losses = evaluation
                .losses
                .iter()
                .map(|loss| &loss.loss)
                .collect::<Vec<_>>();
            if has_rounding_loss(row.name, case.expected) {
                assert!(
                    losses
                        .iter()
                        .any(|loss| matches!(loss, ValueLoss::Decimal(_))),
                    "{} retains decimal rounding loss",
                    row.name
                );
            } else {
                assert!(losses.is_empty(), "{} has no decimal loss", row.name);
            }
            assert!(evaluation.location.is_none() || matches!(case.expected, Expected::Refused));
        }
    }
}
