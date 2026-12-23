// SPDX-License-Identifier: AGPL-3.0-or-later
//! Selected Boolean scalar operations evaluated through independently checked FSL bodies.

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;
use filament_eval::FamilyOutcome;
use filament_exact::{Outcome, Value};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use ix_trace_rs::trace;

struct Row {
    name: String,
    syntax: &'static str,
    unary: bool,
    lazy: bool,
    cases: Vec<(&'static str, &'static str, bool)>,
}
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for (name, syntax, answers) in [
        ("band", "and", [false, false, false, true]),
        ("bor", "or", [false, true, true, true]),
        ("bimplies", "implies", [true, true, false, true]),
        ("beq", "=", [true, false, false, true]),
        ("bne", "!=", [false, true, true, false]),
    ] {
        let pairs = [
            ("false", "false"),
            ("false", "true"),
            ("true", "false"),
            ("true", "true"),
        ];
        rows.push(Row {
            name: name.to_owned(),
            syntax,
            unary: false,
            lazy: false,
            cases: pairs
                .into_iter()
                .zip(answers)
                .map(|((left, right), answer)| (left, right, answer))
                .collect(),
        });
    }
    rows.push(Row {
        name: "bnot".into(),
        syntax: "not",
        unary: true,
        lazy: false,
        cases: vec![("false", "false", true), ("true", "false", false)],
    });
    for (name, syntax, left, expected) in [
        ("lazyand", "and", "false", false),
        ("lazyor", "or", "true", true),
        ("lazyimplies", "implies", "false", true),
    ] {
        rows.push(Row {
            name: name.into(),
            syntax,
            unary: false,
            lazy: true,
            cases: vec![(left, "(1 / 0 = 1)", expected)],
        });
    }
    rows.into_iter()
        .flat_map(|row| {
            row.cases
                .iter()
                .enumerate()
                .map(|(index, case)| Row {
                    name: format!("{}truth{index}", row.name),
                    syntax: row.syntax,
                    unary: row.unary,
                    lazy: row.lazy,
                    cases: vec![*case],
                })
                .collect::<Vec<_>>()
        })
        .collect()
}
fn source(rows: &[Row]) -> String {
    let mut source = String::from(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n",
    );
    for row in rows {
        let (a, b, _) = row.cases[0];
        let expression = if row.unary {
            format!("{} {a}", row.syntax)
        } else {
            format!("{a} {} {b}", row.syntax)
        };
        source.push_str(&format!(
            "function {} using v(): Boolean pure {{ {expression} }}\n",
            row.name
        ));
    }
    source
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn selected_scalar_operations_match_independently_checked_fsl_bodies() {
    let rows = rows();
    let checked = family_checked_source::checked(&source(&rows));
    let authority = checked.package();
    for row in &rows {
        let (_, _, expected) = row.cases[0];
        let owner = support::request_owner::RequestOwner::new();
        let evaluation = authority
            .call(
                &QualifiedName::unqualified(row.name.clone(), &owner.bounds, &owner.workspace)
                    .expect("checked function"),
                Vec::new(),
                &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                &mut owner.eval_context(),
            )
            .expect("checked Boolean route");
        assert!(
            matches!(evaluation.outcome,FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual))) if actual==expected),
            "{}: {:?}",
            row.name,
            evaluation.outcome
        );
        assert!(evaluation.location.is_none());
        assert!(evaluation.losses.is_empty());
    }
}
