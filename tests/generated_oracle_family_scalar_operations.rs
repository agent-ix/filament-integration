// SPDX-License-Identifier: AGPL-3.0-or-later
//! Selected scalar operation rows, independently checked and executed natively.

#[path = "support/family_function_selection.rs"]
mod family_function_selection;
#[path = "support/family_scalar_limits.rs"]
mod family_scalar_limits;
#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/oracle_observation.rs"]
mod oracle_observation;

use family_scalar_limits::limits;

use filament_contract_codegen::{
    derive_exact_scalar_items, generate_exact_scalar_oracles, ClaimDisposition,
    ExactScalarOperation, OperationProvenance,
};
use filament_contract_ir::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm,
};
use filament_eval::FamilyOutcome;
use filament_exact::{ChargePoint, Integer, LimitKind, Meter, Outcome, Value};
use ix_trace_rs::trace;
#[path = "support/family_checked_source.rs"]
mod family_checked_source;
use family_checked_source::checked;

struct Row {
    name: String,
    syntax: &'static str,
    unary: bool,
    lazy: bool,
    cases: Vec<(&'static str, &'static str, Value)>,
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
        rows.push(Row {
            name: name.to_owned(),
            syntax,
            unary: false,
            lazy: false,
            cases: [
                ("false", "false"),
                ("false", "true"),
                ("true", "false"),
                ("true", "true"),
            ]
            .into_iter()
            .zip(answers)
            .map(|((a, b), value)| (a, b, Value::Boolean(value)))
            .collect(),
        });
    }
    rows.push(Row {
        name: "bnot".to_owned(),
        syntax: "not",
        unary: true,
        lazy: false,
        cases: vec![
            ("false", "false", Value::Boolean(true)),
            ("true", "false", Value::Boolean(false)),
        ],
    });
    for (name, syntax, left, expected) in [
        ("lazyand", "and", "false", false),
        ("lazyor", "or", "true", true),
        ("lazyimplies", "implies", "false", true),
    ] {
        rows.push(Row {
            name: name.to_owned(),
            syntax,
            unary: false,
            lazy: true,
            cases: vec![(left, "(1 = 1)", Value::Boolean(expected))],
        });
    }
    rows.into_iter()
        .flat_map(|row| {
            row.cases
                .into_iter()
                .enumerate()
                .map(|(index, case)| Row {
                    name: format!("{}truth{index}", row.name),
                    syntax: row.syntax,
                    unary: row.unary,
                    lazy: row.lazy,
                    cases: vec![case],
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn source(rows: &[Row]) -> String {
    let mut source =
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n"
            .to_owned();
    for row in rows {
        let result = "Boolean";
        let expression = |a: &str, b: &str| {
            if row.unary {
                format!("{} {a}", row.syntax)
            } else {
                format!("{a} {} {b}", row.syntax)
            }
        };
        source.push_str(&format!(
            "function {} using v(): {result} pure {{ {} }}\n",
            row.name,
            expression(row.cases[0].0, row.cases[0].1)
        ));
    }
    source
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn selected_scalar_operations_match_independently_checked_fsl_bodies() {
    let rows = rows();
    let source = source(&rows);
    let producer = checked(&source);
    let emitted = fsl_replay::spine::package(
        &producer,
        fsl_replay::spine::PackageEmissionLimits::default(),
        &filament_exact::Cancel::new(),
    )
    .expect("original checked source emits");
    let emission = emitted.value().emission();
    assert!(emission.omitted().is_empty());
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    let CheckedPackageV2ReadResult::Admitted(package) = CheckedPackageV2::read(
        emission.package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) else {
        panic!("exact emitted V2 admits");
    };
    let nodes = rows
        .iter()
        .map(|row| family_function_selection::body(&package, &row.name))
        .collect::<Vec<_>>();
    let items = derive_exact_scalar_items(&package, &nodes)
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            result.unwrap_or_else(|error| {
                panic!("{} genuine source derivation: {error:?}", rows[index].name)
            })
        })
        .collect::<Vec<_>>();
    for (row, item) in rows.iter().zip(&items) {
        assert!(
            matches!(
                &item.operation,
                ExactScalarOperation::Boolean {
                    right_may_stop,
                    ..
                } if *right_may_stop == row.lazy
            ) || matches!(
                &item.operation,
                ExactScalarOperation::Equality {
                    operands: filament_contract_codegen::EqualityOperandKind::Boolean,
                    ..
                }
            ),
            "selected Boolean row: {:?}",
            item.operation
        );
    }
    let output =
        generate_exact_scalar_oracles(&package, &items).expect("original operation items generate");
    assert_eq!(output.claim_map.items.len(), rows.len());
    let authority = checked(&source);
    let authority = authority.package();
    let mut expected = Vec::new();
    let mut driver = String::from(
        r#"
mod oracle_observation;
use filament_exact::{Meter,Outcome,ScalarLimits,Value};
fn lift<T>(outcome: Outcome<T>, value: impl FnOnce(T)->Value)->Outcome<Value> {
    match outcome { Outcome::Completed(v)=>Outcome::Completed(value(v)), Outcome::Undefined(v)=>Outcome::Undefined(v), Outcome::Refused(v)=>Outcome::Refused(v), Outcome::Incomplete(v)=>Outcome::Incomplete(v) }
}
#[test]
fn observe() {
"#,
    );
    for (index, row) in rows.iter().enumerate() {
        let claims = output
            .claim_map
            .items
            .iter()
            .filter(|claim| claim.node_id == nodes[index])
            .collect::<Vec<_>>();
        let [claim] = claims.as_slice() else {
            panic!("one selected original claim");
        };
        assert_eq!(claim.operation.provenance, OperationProvenance::IrConfirmed);
        let ClaimDisposition::Generated(generated) = &claim.result else {
            panic!("{} generates: {:?}", row.name, claim.result);
        };
        for (left, right, value) in &row.cases {
            let name = row.name.clone();
            let graph = authority.checker_record();
            let identity = graph
                .function_identity(&name)
                .expect("authored function identity");
            let function = graph
                .checked()
                .functions()
                .function_by_identity(&identity)
                .expect("actual checked function body");
            for work in [1024, 0, 1] {
                let mut meter = Meter::new(limits(work));
                let evaluation = fsl_eval::value::evaluate_closed_with_frame(
                    &authority,
                    function.body(),
                    function.slots(),
                    Vec::new(),
                    function.formed_units(),
                    &mut meter,
                )
                .expect("public checked body evaluation");
                let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
                    panic!("selected scalar value family");
                };
                let equality = matches!(
                    items[index].operation,
                    ExactScalarOperation::Equality { .. }
                );
                if work == 1024 || (work == 1 && !equality) {
                    match (&outcome, value) {
                        (Outcome::Completed(Value::Boolean(actual)), Value::Boolean(expected)) => {
                            assert_eq!(actual, expected, "{name}")
                        }
                        _ => panic!("{name} required typed completion: {outcome:?}"),
                    }
                    assert!(evaluation.location.is_none());
                }
                if work == 0 || (work == 1 && equality) {
                    let point = if equality {
                        ChargePoint::EqualityPlanForm
                    } else {
                        ChargePoint::BooleanResultRetain
                    };
                    let next = Integer::from(if equality { 2_u64 } else { 1_u64 });
                    assert!(
                        matches!(&outcome,Outcome::Incomplete(stop)
                        if stop.limit_kind==LimitKind::WorkUnits && stop.limit==work
                        && stop.consumed==0 && stop.next_charge==next && stop.charge_point==point),
                        "{name}: {outcome:?}"
                    );
                    assert!(meter.admitted_charges().is_empty());
                    for kind in LimitKind::ALL {
                        assert_eq!(meter.consumed(kind), 0, "{name}: {kind:?}");
                    }
                    assert!(evaluation.location.is_some());
                }
                assert!(evaluation.losses.is_empty());
                let losses = evaluation
                    .losses
                    .into_iter()
                    .map(|loss| loss.loss)
                    .collect::<Vec<_>>();
                expected.push(oracle_observation::snapshot(&outcome, &losses, &meter));
                let arguments = if row.unary {
                    (*left).to_owned()
                } else if row.lazy {
                    format!("{left}, |_: &mut Meter| -> Outcome<bool> {{ panic!(\"short-circuit right evaluated\") }}")
                } else {
                    format!("{left}, {right}")
                };
                driver.push_str(&format!(r#"
{{ let mut meter=Meter::new({:?});
let actual=filament_exact_scalar_oracles::{}({}, &mut meter).expect("original scalar operand admission");
let actual=lift(actual,Value::Boolean);
let losses=Vec::<filament_semantic_value::loss::ValueLoss>::new();
println!("IT019_OBSERVATION {{}}",oracle_observation::snapshot(&actual,&losses,&meter)); }}
"#,limits(work),generated.symbol,arguments));
            }
        }
    }
    driver.push_str("}\n");
    assert_eq!(
        generated_oracle::execute(&output.artifacts, &driver),
        expected
    );
}
