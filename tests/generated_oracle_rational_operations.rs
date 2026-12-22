// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original parameterized Rational arithmetic evaluated through checked FSL.

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;
use filament_eval::FamilyOutcome;
use filament_exact::{Integer, Outcome, Rational, Value};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use ix_trace_rs::trace;

#[derive(Clone, Copy)]
enum Expected {
    Rational(i64, i64),
    Boolean(bool),
}
struct Case {
    args: &'static [(i64, i64)],
    expected: Expected,
}
struct Row {
    name: &'static str,
    expr: &'static str,
    params: &'static str,
    result: &'static str,
    ints: bool,
    cases: &'static [Case],
}
const RR: &str = "Rational[-200,200;1,200]";
const fn r(args: &'static [(i64, i64)], n: i64, d: i64) -> Case {
    Case {
        args,
        expected: Expected::Rational(n, d),
    }
}
const fn b(args: &'static [(i64, i64)], v: bool) -> Case {
    Case {
        args,
        expected: Expected::Boolean(v),
    }
}
const ROWS: &[Row] = &[
    Row {
        name: "radd",
        expr: "left + right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: RR,
        ints: false,
        cases: &[
            r(&[(1, 2), (1, 3)], 5, 6),
            r(&[(9, 1), (9, 1)], 18, 1),
            r(&[(-9, 1), (-9, 1)], -18, 1),
        ],
    },
    Row {
        name: "rsub",
        expr: "left - right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: RR,
        ints: false,
        cases: &[r(&[(4, 3), (7, 2)], -13, 6), r(&[(9, 1), (-9, 1)], 18, 1)],
    },
    Row {
        name: "rmul",
        expr: "left * right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: RR,
        ints: false,
        cases: &[
            r(&[(2, 3), (3, 4)], 1, 2),
            r(&[(9, 1), (9, 1)], 81, 1),
            r(&[(-9, 1), (9, 1)], -81, 1),
        ],
    },
    Row {
        name: "rneg",
        expr: "-left",
        params: "left: Rational[-9,9;1,9]",
        result: RR,
        ints: false,
        cases: &[r(&[(7, 3)], -7, 3), r(&[(-9, 1)], 9, 1)],
    },
    Row {
        name: "rdiv",
        expr: "left / right",
        params: "left: Rational[-9,9;1,9], right: Rational[1,9;1,9]",
        result: RR,
        ints: false,
        cases: &[
            r(&[(1, 2), (3, 4)], 2, 3),
            r(&[(-9, 1), (1, 9)], -81, 1),
            r(&[(9, 1), (9, 1)], 1, 1),
        ],
    },
    Row {
        name: "idiv",
        expr: "left / right",
        params: "left: Int[-9,9], right: Int[1,9]",
        result: RR,
        ints: true,
        cases: &[
            r(&[(7, 1), (2, 1)], 7, 2),
            r(&[(-9, 1), (9, 1)], -1, 1),
            r(&[(9, 1), (1, 1)], 9, 1),
        ],
    },
    Row {
        name: "rless",
        expr: "left < right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: "Boolean",
        ints: false,
        cases: &[
            b(&[(1, 3), (1, 2)], true),
            b(&[(1, 2), (1, 2)], false),
            b(&[(1, 2), (1, 3)], false),
        ],
    },
    Row {
        name: "rlessOrEqual",
        expr: "left <= right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: "Boolean",
        ints: false,
        cases: &[
            b(&[(1, 3), (1, 2)], true),
            b(&[(1, 2), (1, 2)], true),
            b(&[(1, 2), (1, 3)], false),
        ],
    },
    Row {
        name: "rgreater",
        expr: "left > right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: "Boolean",
        ints: false,
        cases: &[
            b(&[(1, 3), (1, 2)], false),
            b(&[(1, 2), (1, 2)], false),
            b(&[(1, 2), (1, 3)], true),
        ],
    },
    Row {
        name: "rgreaterOrEqual",
        expr: "left >= right",
        params: "left: Rational[-9,9;1,9], right: Rational[-9,9;1,9]",
        result: "Boolean",
        ints: false,
        cases: &[
            b(&[(1, 3), (1, 2)], false),
            b(&[(1, 2), (1, 2)], true),
            b(&[(1, 2), (1, 3)], true),
            b(&[(9, 1), (-9, 1)], true),
        ],
    },
];

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn original_rational_operations_agree_with_checked_fsl_results() {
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
            let args = case
                .args
                .iter()
                .map(|(n, d)| {
                    if row.ints {
                        Value::Integer(Integer::from(*n))
                    } else {
                        Value::Rational(
                            Rational::from_parts(
                                &Integer::from(*n),
                                &Integer::from(*d),
                                &owner.bounds,
                                &owner.workspace,
                            )
                            .expect("authored rational input admits"),
                        )
                    }
                })
                .collect();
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
                .expect("checked route");
            let FamilyOutcome::Evaluated(Outcome::Completed(actual)) = evaluation.outcome else {
                panic!("{} completes: {:?}", row.name, evaluation.outcome);
            };
            let expected = match case.expected {
                Expected::Boolean(v) => Value::Boolean(v),
                Expected::Rational(n, d) => Value::Rational(
                    Rational::from_parts(
                        &Integer::from(n),
                        &Integer::from(d),
                        &owner.bounds,
                        &owner.workspace,
                    )
                    .expect("expected rational admits"),
                ),
            };
            match (actual, expected) {
                (Value::Boolean(actual), Value::Boolean(expected)) => {
                    assert_eq!(actual, expected, "{} {:?}", row.name, case.args)
                }
                (Value::Rational(actual), Value::Rational(expected)) => {
                    assert_eq!(actual, expected, "{} {:?}", row.name, case.args)
                }
                (actual, expected) => panic!(
                    "{} {:?} produced {actual:?}, expected {expected:?}",
                    row.name, case.args
                ),
            }
            assert!(evaluation.location.is_none());
            assert!(evaluation.losses.is_empty());
        }
    }
}
