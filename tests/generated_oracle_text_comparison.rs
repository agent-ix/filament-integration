// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original Text comparisons through checked FSL request routes.

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{Outcome, Text, TextProfile, TextType, Value, text_from_str};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_semantics::model::object_environment::ObjectEnvironment;
use ix_trace_rs::trace;

struct Row {
    name: &'static str,
    syntax: &'static str,
    left: &'static str,
    right: &'static str,
    expected: Expected,
}

#[derive(Clone, Copy)]
enum Expected {
    Fixed(bool),
    CanonicalEquivalent,
}

impl Expected {
    fn value(self, profile: TextProfile) -> bool {
        match self {
            Self::Fixed(value) => value,
            Self::CanonicalEquivalent => matches!(
                profile,
                TextProfile::Nfc | TextProfile::Nfd | TextProfile::Nfkc | TextProfile::Nfkd
            ),
        }
    }
}

struct Case<'a> {
    name: String,
    profile: TextProfile,
    row: &'a Row,
}

const ROWS: &[Row] = &[
    Row {
        name: "equal",
        syntax: "=",
        left: "e\u{301}",
        right: "é",
        expected: Expected::CanonicalEquivalent,
    },
    Row {
        name: "unequal",
        syntax: "!=",
        left: "a",
        right: "b",
        expected: Expected::Fixed(true),
    },
    Row {
        name: "less",
        syntax: "<",
        left: "a",
        right: "b",
        expected: Expected::Fixed(true),
    },
    Row {
        name: "greater",
        syntax: ">",
        left: "a",
        right: "b",
        expected: Expected::Fixed(false),
    },
    Row {
        name: "less_or_equal",
        syntax: "<=",
        left: "a",
        right: "a",
        expected: Expected::Fixed(true),
    },
    Row {
        name: "greater_or_equal",
        syntax: ">=",
        left: "a",
        right: "b",
        expected: Expected::Fixed(false),
    },
];

fn input_cases(row: &Row) -> Vec<(&'static str, &'static str, Expected)> {
    let boundary = match row.name {
        "equal" => ("", "", Expected::Fixed(true)),
        "unequal" => ("abcdefghijklmnop", "", Expected::Fixed(true)),
        "less" => ("", "abcdefghijklmnop", Expected::Fixed(true)),
        "greater" => ("abcdefghijklmnop", "", Expected::Fixed(true)),
        "less_or_equal" => (
            "abcdefghijklmnop",
            "abcdefghijklmnop",
            Expected::Fixed(true),
        ),
        "greater_or_equal" => ("", "", Expected::Fixed(true)),
        _ => panic!("unselected text comparison row"),
    };
    vec![(row.left, row.right, row.expected), boundary]
}

fn text(value: &str, profile: TextProfile, owner: &support::request_owner::RequestOwner) -> Text {
    text_from_str(
        value,
        &TextType::new(0, 16, profile).expect("authored text bounds"),
        &owner.bounds,
        &owner.workspace,
    )
    .completed()
    .expect("authored operand admits under request bounds")
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn original_text_comparisons_use_owned_bounds() {
    let cases = TextProfile::ALL
        .into_iter()
        .enumerate()
        .flat_map(|(profile_index, profile)| {
            ROWS.iter().map(move |row| Case {
                name: format!("text{profile_index}_{}", row.name),
                profile,
                row,
            })
        })
        .collect::<Vec<_>>();
    let mut source = String::from(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n",
    );
    for case in &cases {
        source.push_str(&format!(
            "function {} using v(left: Text[0,16;{}], right: Text[0,16;{}]): Boolean pure {{ left {} right }}\n",
            case.name, case.profile.as_str(), case.profile.as_str(), case.row.syntax,
        ));
    }
    let checked_source = family_checked_source::checked(&source);
    let checked = checked_source.package();
    let objects = ObjectEnvironment::default();
    for case in &cases {
        for (left_input, right_input, expected) in input_cases(case.row) {
            let owner = support::request_owner::RequestOwner::new();
            let left = text(left_input, case.profile, &owner);
            let right = text(right_input, case.profile, &owner);
            let evaluation = checked
                .call(
                    &QualifiedName::unqualified(case.name.clone(), &owner.bounds, &owner.workspace)
                        .expect("function name"),
                    vec![Value::Text(left), Value::Text(right)],
                    &objects,
                    &mut owner.eval_context(),
                )
                .expect("checked text comparison route");
            let FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual))) =
                &evaluation.outcome
            else {
                panic!("{} typed text result: {:?}", case.name, evaluation.outcome);
            };
            assert_eq!(
                *actual,
                expected.value(case.profile),
                "{} inputs {left_input:?} / {right_input:?}",
                case.name
            );
            assert!(
                evaluation.losses.is_empty(),
                "{}: {:?}",
                case.name,
                evaluation.losses
            );
            assert!(
                evaluation.location.is_none(),
                "{} source location: {:?}",
                case.name,
                evaluation.location
            );
        }
    }
}
