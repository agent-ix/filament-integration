// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original Text comparisons against generated native scalar oracles.

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/family_function_selection.rs"]
mod family_function_selection;
#[path = "support/family_scalar_limits.rs"]
mod family_scalar_limits;
#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/oracle_observation.rs"]
mod oracle_observation;

use filament_contract_codegen::{
    derive_exact_scalar_items, generate_exact_scalar_oracles, ClaimDisposition,
    ExactScalarOperation, OperationProvenance,
};
use filament_contract_ir::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm,
};
use filament_eval::FamilyOutcome;
use filament_exact::{
    admit_text, LimitKind, Meter, Outcome, Text, TextPayload, TextProfile, TextType, Value,
};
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

fn text(value: &str, profile: TextProfile) -> Text {
    admit_text(
        &TextPayload::from_utf8(value.as_bytes()).expect("authored UTF-8"),
        &TextType::new(0, 16, profile).expect("authored text bounds"),
        &mut Meter::new(family_scalar_limits::limits(1024)),
    )
    .completed()
    .expect("authored operand admits independently of comparison")
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn original_text_comparisons_agree_with_generated_native_observations() {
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
    let producer = family_checked_source::checked(&source);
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
        panic!("exact emitted package admits");
    };
    let nodes = cases
        .iter()
        .map(|case| family_function_selection::body(&package, &case.name))
        .collect::<Vec<_>>();
    let items = derive_exact_scalar_items(&package, &nodes)
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            result.unwrap_or_else(|error| {
                panic!("{} genuine source derivation: {error:?}", cases[index].name)
            })
        })
        .collect::<Vec<_>>();
    let output = generate_exact_scalar_oracles(&package, &items)
        .expect("original text comparisons generate");
    assert_eq!(output.claim_map.items.len(), cases.len());
    let authority = family_checked_source::checked(&source);
    let authority = authority.package();
    let mut expected = Vec::new();
    let mut driver = String::from(
        r#"
mod oracle_observation;
use filament_exact::{admit_text,Meter,Outcome,ScalarLimits,TextPayload,TextProfile,TextType,Value};
fn text(value: &str, profile: TextProfile) -> filament_exact::Text {
    admit_text(&TextPayload::from_utf8(value.as_bytes()).expect("authored UTF-8"),
        &TextType::new(0,16,profile).expect("authored text bounds"),
        &mut Meter::new(ScalarLimits { integer_bits:1024,decimal_digits:1024,scale_expansion:1024,text_input_bytes:1024,text_scalars:1024,normalized_scalars:1024,unit_edges:1024,value_occurrences:1024,work_units:1024,result_units:1024 }))
    .completed().expect("authored operand admits independently of comparison")
}

fn lift(outcome: Outcome<bool>)->Outcome<Value> { match outcome { Outcome::Completed(v)=>Outcome::Completed(Value::Boolean(v)),Outcome::Undefined(v)=>Outcome::Undefined(v),Outcome::Refused(v)=>Outcome::Refused(v),Outcome::Incomplete(v)=>Outcome::Incomplete(v) } }
#[test]
fn observe() {
"#,
    );
    for (index, case) in cases.iter().enumerate() {
        let row = case.row;
        let claims = output
            .claim_map
            .items
            .iter()
            .filter(|claim| claim.node_id == nodes[index])
            .collect::<Vec<_>>();
        let [claim] = claims.as_slice() else {
            panic!("one original text claim for {}", case.name);
        };
        assert_eq!(claim.operation.provenance, OperationProvenance::IrConfirmed);
        assert!(
            matches!(
                &items[index].operation,
                ExactScalarOperation::TextComparison { .. }
            ),
            "{} selected operation: {:?}",
            case.name,
            items[index].operation
        );
        let ClaimDisposition::Generated(generated) = &claim.result else {
            panic!("{} generates: {:?}", case.name, claim.result);
        };
        let identity = authority
            .checker_record()
            .function_identity(&case.name)
            .expect("authored function identity");
        let function = authority
            .checker_record()
            .checked()
            .functions()
            .function_by_identity(&identity)
            .expect("actual checked body");
        for (left_input, right_input, expected_input) in input_cases(row) {
            let left = text(left_input, case.profile);
            let right = text(right_input, case.profile);
            for work in [1024, 0, 1] {
                let mut meter = Meter::new(family_scalar_limits::limits(work));
                let evaluation = fsl_eval::value::evaluate_closed_with_frame(
                    &authority,
                    function.body(),
                    function.slots(),
                    vec![Value::Text(left.clone()), Value::Text(right.clone())],
                    function.formed_units(),
                    &mut meter,
                )
                .expect("public checked body evaluation");
                let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
                    panic!("selected text value family");
                };
                if work == 1024 {
                    assert!(
                        matches!(&outcome, Outcome::Completed(Value::Boolean(value))
                        if *value == expected_input.value(case.profile)),
                        "{} required typed result: {outcome:?}",
                        case.name
                    );
                    assert!(evaluation.location.is_none());
                } else if work == 0 {
                    assert!(
                        matches!(&outcome, Outcome::Incomplete(stop)
                        if stop.limit_kind == LimitKind::WorkUnits
                            && stop.limit == 0
                            && stop.consumed == 0),
                        "{} required work-zero stop: {outcome:?}",
                        case.name
                    );
                    assert!(evaluation.location.is_some());
                } else if matches!(&outcome, Outcome::Incomplete(_)) {
                    assert!(evaluation.location.is_some());
                }
                assert!(
                    evaluation.losses.is_empty(),
                    "{}: {:?}",
                    case.name,
                    evaluation.losses
                );
                let losses = evaluation
                    .losses
                    .into_iter()
                    .map(|loss| loss.loss)
                    .collect::<Vec<_>>();
                expected.push(oracle_observation::snapshot(&outcome, &losses, &meter));
                driver.push_str(&format!(r#"
{{ let left=text({:?},TextProfile::{:?}); let right=text({:?},TextProfile::{:?}); let mut meter=Meter::new({:?});
let actual=filament_exact_scalar_oracles::{}(&left,&right,&mut meter).expect("original text operand admission");
let losses=Vec::<filament_semantic_value::loss::ValueLoss>::new();
println!("IT019_OBSERVATION {{}}",oracle_observation::snapshot(&lift(actual),&losses,&meter)); }}
"#, left_input, case.profile, right_input, case.profile, family_scalar_limits::limits(work), generated.symbol));
            }
        }
    }
    driver.push_str("}\n");
    let actual = generated_oracle::execute(&output.artifacts, &driver);
    assert_eq!(actual.len(), expected.len());
    for ((case, left, right, work), (actual, expected)) in cases
        .iter()
        .flat_map(|case| {
            input_cases(case.row)
                .into_iter()
                .flat_map(move |(left, right, _)| {
                    [1024, 0, 1]
                        .into_iter()
                        .map(move |work| (case, left, right, work))
                })
        })
        .zip(actual.iter().zip(&expected))
    {
        assert_eq!(
            actual, expected,
            "{} ({left:?}, {right:?}) at work {work}",
            case.name
        );
    }
}
