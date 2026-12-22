// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original parameterized Integer operations evaluated through the checked FSL route.

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{Integer, Outcome, Value};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use ix_trace_rs::trace;

#[derive(Clone, Copy)]
enum ResultKind {
    Integer(i64),
    Boolean(bool),
}

struct Row {
    name: &'static str,
    expression: &'static str,
    parameters: &'static str,
    arguments: &'static [i64],
    expected: ResultKind,
}

const ROWS: &[Row] = &[
    Row {
        name: "addition",
        expression: "left + right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 1],
        expected: ResultKind::Integer(5),
    },
    Row {
        name: "subtraction",
        expression: "left - right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 7],
        expected: ResultKind::Integer(-3),
    },
    Row {
        name: "multiplication",
        expression: "left * right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 2],
        expected: ResultKind::Integer(8),
    },
    Row {
        name: "negation",
        expression: "-left",
        parameters: "left: Int[-9,9]",
        arguments: &[7],
        expected: ResultKind::Integer(-7),
    },
    Row {
        name: "less",
        expression: "left < right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 7],
        expected: ResultKind::Boolean(true),
    },
    Row {
        name: "greater",
        expression: "left > right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 7],
        expected: ResultKind::Boolean(false),
    },
    Row {
        name: "lessOrEqual",
        expression: "left <= right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 7],
        expected: ResultKind::Boolean(true),
    },
    Row {
        name: "greaterOrEqual",
        expression: "left >= right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 7],
        expected: ResultKind::Boolean(false),
    },
    Row {
        name: "equal",
        expression: "left = right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 4],
        expected: ResultKind::Boolean(true),
    },
    Row {
        name: "unequal",
        expression: "left != right",
        parameters: "left: Int[-9,9], right: Int[-9,9]",
        arguments: &[4, 7],
        expected: ResultKind::Boolean(true),
    },
];

fn cases(row: &Row) -> Vec<(Vec<i64>, ResultKind)> {
    let mut result = vec![(row.arguments.to_vec(), row.expected)];
    let extra: &[(Vec<i64>, ResultKind)] = match row.name {
        "addition" => &[
            (vec![9, 9], ResultKind::Integer(18)),
            (vec![-9, -9], ResultKind::Integer(-18)),
        ],
        "subtraction" => &[
            (vec![9, -9], ResultKind::Integer(18)),
            (vec![-9, 9], ResultKind::Integer(-18)),
        ],
        "multiplication" => &[
            (vec![4, 7], ResultKind::Integer(28)),
            (vec![9, 9], ResultKind::Integer(81)),
            (vec![-9, 9], ResultKind::Integer(-81)),
        ],
        "negation" => &[
            (vec![-9], ResultKind::Integer(9)),
            (vec![9], ResultKind::Integer(-9)),
        ],
        "less" => &[
            (vec![7, 7], ResultKind::Boolean(false)),
            (vec![9, -9], ResultKind::Boolean(false)),
        ],
        "greater" => &[
            (vec![7, 7], ResultKind::Boolean(false)),
            (vec![9, -9], ResultKind::Boolean(true)),
        ],
        "lessOrEqual" => &[
            (vec![7, 7], ResultKind::Boolean(true)),
            (vec![7, 4], ResultKind::Boolean(false)),
            (vec![-9, -9], ResultKind::Boolean(true)),
            (vec![9, -9], ResultKind::Boolean(false)),
        ],
        "greaterOrEqual" => &[
            (vec![7, 7], ResultKind::Boolean(true)),
            (vec![7, 4], ResultKind::Boolean(true)),
            (vec![9, 9], ResultKind::Boolean(true)),
            (vec![-9, 9], ResultKind::Boolean(false)),
        ],
        "equal" => &[
            (vec![9, 9], ResultKind::Boolean(true)),
            (vec![-9, 9], ResultKind::Boolean(false)),
        ],
        "unequal" => &[
            (vec![9, 9], ResultKind::Boolean(false)),
            (vec![-9, 9], ResultKind::Boolean(true)),
        ],
        other => panic!("unexpected Integer row {other}"),
    };
    result.extend_from_slice(extra);
    result
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn original_integer_operations_agree_with_checked_fsl_results() {
    let mut source = String::from(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n",
    );
    for row in ROWS {
        let result_type = match row.expected {
            ResultKind::Integer(_) => "Int[-100,100]",
            ResultKind::Boolean(_) => "Boolean",
        };
        source.push_str(&format!(
            "function {} using v({}): {result_type} pure {{ {} }}\n",
            row.name, row.parameters, row.expression
        ));
    }
    let checked_source = family_checked_source::checked(&source);
    let authority = checked_source.package();
    for row in ROWS {
        for (arguments, expected) in cases(row) {
            let owner = support::request_owner::RequestOwner::new();
            let evaluation = authority
                .call(
                    &QualifiedName::unqualified(
                        row.name.to_owned(),
                        &owner.bounds,
                        &owner.workspace,
                    )
                    .expect("checked function name"),
                    arguments
                        .iter()
                        .map(|value| Value::Integer(Integer::from(*value)))
                        .collect(),
                    &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                    &mut owner.eval_context(),
                )
                .expect("checked source evaluation");
            let FamilyOutcome::Evaluated(Outcome::Completed(actual)) = evaluation.outcome else {
                panic!("{} completes: {:?}", row.name, evaluation.outcome);
            };
            let expected = match expected {
                ResultKind::Integer(v) => Value::Integer(Integer::from(v)),
                ResultKind::Boolean(v) => Value::Boolean(v),
            };
            match (actual, expected) {
                (Value::Integer(actual), Value::Integer(expected)) => {
                    assert_eq!(actual, expected, "{} {arguments:?}", row.name)
                }
                (Value::Boolean(actual), Value::Boolean(expected)) => {
                    assert_eq!(actual, expected, "{} {arguments:?}", row.name)
                }
                (actual, expected) => panic!(
                    "{} {arguments:?} produced {actual:?}, expected {expected:?}",
                    row.name
                ),
            }
            assert!(evaluation.location.is_none());
            assert!(evaluation.losses.is_empty());
        }
    }
}
