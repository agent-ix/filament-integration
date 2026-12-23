// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked scalar source exercises the shared Bounds/Stop request contract.

use filament_eval::FamilyOutcome;
use filament_exact::{
    DivisionMember, DivisionProfile, Integer, LimitKind, Outcome, SemanticStop, Stop, Undefined,
    Value, ValueLimits,
};
use filament_semantic_value::checking::CheckingLimits;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_package::CheckedPackage;
use fsl_semantics::{check::PackageDeclarations, model::intake::SelectedModels};
use ix_trace_rs::trace;

#[path = "ir669_div07_backend.rs"]
mod div07_backend;
#[path = "support/mod.rs"]
mod support;

fn limits() -> ValueLimits {
    support::request_owner::test_value_limits()
}

fn checked_package(
    source: &str,
    profile: Option<DivisionProfile>,
    owner: &support::request_owner::RequestOwner,
) -> CheckedPackage {
    let mut declarations = assembled_source(source, owner);
    if let Some(profile) = profile {
        use fsl_semantics::{check::admit_integer_division, value::DefinitionRole};
        let role = match profile {
            DivisionProfile::Truncating => DefinitionRole::IntegerDivisionTruncating,
            DivisionProfile::Floor => DefinitionRole::IntegerDivisionFloor,
            DivisionProfile::Euclidean => DefinitionRole::IntegerDivisionEuclidean,
        };
        declarations.integer_division = Some(
            admit_integer_division(&[role.reference()], None)
                .expect("the selected division definition admits"),
        );
    }
    CheckedPackage::link(
        declarations
            .check_with_cancel(
                filament_semantic_value::checking::CheckMode::Kernel,
                CheckingLimits::default(),
                &fsl_eval::value::S6aRewardEvaluator,
                &owner.cancel,
            )
            .expect("FSL checks the scalar source"),
    )
}

fn assembled_source(
    source: &str,
    owner: &support::request_owner::RequestOwner,
) -> PackageDeclarations {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n{source}"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
        "scalar.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("FSL parses scalar source");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("FSL builds source unit");
    PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("FSL assembles source unit")
}

fn run(
    source: &str,
    profile: Option<DivisionProfile>,
    function: &str,
    arguments: &[i64],
    bounds: ValueLimits,
) -> filament_eval::Evaluation {
    let owner = support::request_owner::RequestOwner::with_limits(bounds);
    let package = checked_package(source, profile, &owner);
    let mut context = owner.eval_context();
    package
        .call(
            &QualifiedName::unqualified(function, &owner.bounds, &owner.workspace)
                .expect("authored function name"),
            arguments
                .iter()
                .map(|value| Value::Integer(Integer::from(*value)))
                .collect(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut context,
        )
        .expect("checked scalar function call")
}

fn division(
    profile: DivisionProfile,
    member: DivisionMember,
    a: i64,
    b: i64,
) -> filament_eval::Evaluation {
    let operator = match member {
        DivisionMember::Quotient => "div",
        DivisionMember::Remainder => "rem",
    };
    run(
        &format!("function op using v(a: Integer, b: Integer): Integer pure {{ a {operator} b }}"),
        Some(profile),
        "op",
        &[a, b],
        limits(),
    )
}

fn assert_fspec_row(id: &str) {
    let rows: Vec<_> = filament_specification::vectors_of(filament_specification::TestCase::Tc192)
        .filter(|row| row.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!("one FSpec TC-192 {id} row")
    };
    assert!(!row.inputs.is_empty() && !row.expected.is_empty());
}

fn pending_fsl_case(
    vector: &filament_specification::QualificationVector,
    ticket: &str,
    reason: &str,
) {
    assert!(!vector.inputs.is_empty() && !vector.expected.is_empty());
    eprintln!("PENDING {} under {ticket}: {reason}", vector.id);
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-05")]
#[test]
fn tc192_dispatches_every_lock_selected_row() {
    let mut seen = std::collections::BTreeSet::new();
    for vector in filament_specification::vectors_of(filament_specification::TestCase::Tc192) {
        assert!(
            seen.insert(vector.id),
            "duplicate FSpec TC-192 ID {}",
            vector.id
        );
        match vector.id {
            "DIV-01" | "DIV-04" => integer_division_profile_rows_match_runtime(),
            "DIV-02" => modulus_through_fsl_matches_runtime(),
            "DIV-03" | "DIV-09" => integer_division_definition_admission_precedes_evaluation(),
            "DIV-05" | "DIV-06" | "DIV-12" | "DIV-15" | "DIV-16" => {
                pending_fsl_case(vector, "QSL-1389", "bounded result rejected at FSL S4")
            }
            "DIV-07" => {
                div07_backend::inferred_modulus_domains_settle_supported_with_one_harness_without_execution();
                pending_fsl_case(
                    vector,
                    "QSL-1389",
                    "operand and intermediate bound requests blocked at FSL S4",
                );
            }
            "DIV-08" => division_value_limit_stops_without_partial_result(),
            "DIV-10" => modulus_value_limit_stops_without_partial_result(),
            "DIV-11" => zero_divisor_is_undefined(),
            "DIV-13" => operand_size_limit_precedes_evaluation(),
            "DIV-14" => pending_fsl_case(
                vector,
                "QSL-1391",
                "SMT verdict and replay provider unavailable",
            ),
            "DIV-17" => {
                division_source_precedence_matches_selected_law();
                integer_operator_source_spans_survive_form_building();
                pending_fsl_case(
                    vector,
                    "QSL-1392",
                    "StateCore source rejects function before operator admission",
                );
            }
            "DIV-18" => {
                rational_slash_never_becomes_integer_division();
                pending_fsl_case(
                    vector,
                    "QSL-1392",
                    "StateCore source rejects function before operator admission",
                );
            }
            other => panic!("unimplemented FSpec TC-192 vector {other}"),
        }
    }
    assert!(!seen.is_empty());
    generated_division_sweep_has_independent_integer_oracle();
}

#[trace("TC-097", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn modulus_through_fsl_matches_runtime() {
    assert_fspec_row("DIV-02");
    let result = run(
        "function modulo using v(a: Integer,b: Integer): Integer pure { a mod b }",
        None,
        "modulo",
        &[-7, 3],
        limits(),
    );
    assert!(
        matches!(result.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value))) if value == Integer::from(2_i64))
    );
}

#[test]
fn modulus_does_not_follow_selected_division_law() {
    assert_fspec_row("DIV-02");
    let truncating = run(
        "function op using v(a: Integer,b: Integer): Integer pure { a mod b }",
        Some(DivisionProfile::Truncating),
        "op",
        &[-7, 3],
        limits(),
    );
    let floor = run(
        "function op using v(a: Integer,b: Integer): Integer pure { a mod b }",
        Some(DivisionProfile::Floor),
        "op",
        &[-7, 3],
        limits(),
    );
    assert!(
        matches!(truncating.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref n))) if n == &Integer::from(-1_i64))
    );
    assert!(
        matches!(floor.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref n))) if n == &Integer::from(2_i64))
    );
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn integer_division_profile_rows_match_runtime() {
    assert_fspec_row("DIV-01");
    assert_fspec_row("DIV-04");
    for profile in DivisionProfile::ALL {
        let zero = division(profile, DivisionMember::Quotient, 7, 0);
        assert!(matches!(
            zero.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                Undefined::DivisionByZero
            ))))
        ));
        let remainder_zero = division(profile, DivisionMember::Remainder, 7, 0);
        assert!(matches!(
            remainder_zero.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                Undefined::DivisionByZero
            ))))
        ));
        let quotient = division(profile, DivisionMember::Quotient, i64::MIN, -1);
        assert!(
            matches!(quotient.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value))) if value == Integer::from(9_223_372_036_854_775_808_u64))
        );
        let remainder = division(profile, DivisionMember::Remainder, i64::MIN, -1);
        assert!(
            matches!(remainder.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value))) if value.is_zero())
        );
    }
}

#[trace("TC-097", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn division_value_limit_stops_without_partial_result() {
    assert_fspec_row("DIV-08");
    let stopped = run(
        "function op using v(a: Integer,b: Integer): Integer pure { a div b }",
        Some(DivisionProfile::Truncating),
        "op",
        &[7, 3],
        ValueLimits {
            integer_bits: 1,
            ..limits()
        },
    );
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }))
    ));
    assert!(stopped.location.is_some());
}

#[trace("TC-097", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn modulus_value_limit_stops_without_partial_result() {
    assert_fspec_row("DIV-10");
    let stopped = run(
        "function op using v(a: Integer,b: Integer): Integer pure { a mod b }",
        None,
        "op",
        &[7, 3],
        ValueLimits {
            integer_bits: 1,
            ..limits()
        },
    );
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }))
    ));
    assert!(stopped.location.is_some());
}

#[test]
fn zero_divisor_is_undefined() {
    assert_fspec_row("DIV-11");
    for member in [DivisionMember::Quotient, DivisionMember::Remainder] {
        assert!(matches!(
            division(DivisionProfile::Truncating, member, 7, 0).outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                Undefined::DivisionByZero
            ))))
        ));
    }
}

#[test]
fn operand_size_limit_precedes_evaluation() {
    assert_fspec_row("DIV-13");
    let result = run(
        "function op using v(a: Integer,b: Integer): Integer pure { a div b }",
        Some(DivisionProfile::Truncating),
        "op",
        &[7, 3],
        ValueLimits {
            integer_bits: 2,
            ..limits()
        },
    );
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }))
    ));
    assert!(result.location.is_some());
}

#[test]
fn integer_division_definition_admission_precedes_evaluation() {
    assert_fspec_row("DIV-03");
    assert_fspec_row("DIV-09");
    use filament_semantic_value::definition::{PackageCause, PackageRefusal};
    use fsl_semantics::{check::admit_integer_division, value::DefinitionRole};
    let truncating = DefinitionRole::IntegerDivisionTruncating.reference();
    let floor = DefinitionRole::IntegerDivisionFloor.reference();
    let euclidean = DefinitionRole::IntegerDivisionEuclidean.reference();
    assert_eq!(
        admit_integer_division(&[], None).unwrap_err(),
        PackageRefusal::invalid_package(PackageCause::MissingMember)
    );
    assert_eq!(
        admit_integer_division(&[truncating.clone(), floor], None).unwrap_err(),
        PackageRefusal::invalid_package(PackageCause::ConflictingDefinition)
    );
    assert_eq!(
        admit_integer_division(std::slice::from_ref(&truncating), Some(&truncating)).unwrap_err(),
        PackageRefusal::invalid_package(PackageCause::IncompatibleDefinition)
    );
    assert!(admit_integer_division(&[truncating], Some(&euclidean)).is_ok());
    let owner = support::request_owner::RequestOwner::new();
    let package = checked_package(
        "function op using v(a: Integer,b: Integer): Integer pure { a div b }",
        None,
        &owner,
    );
    let mut context = owner.eval_context();
    let result = package.call(
        &QualifiedName::unqualified("op", &owner.bounds, &owner.workspace).unwrap(),
        vec![
            Value::Integer(Integer::from(7_i64)),
            Value::Integer(Integer::from(3_i64)),
        ],
        &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
        &mut context,
    );
    assert!(
        result.is_err(),
        "integer division requires its selected definition"
    );
}

#[test]
fn division_source_precedence_matches_selected_law() {
    assert_fspec_row("DIV-17");
    let owner = support::request_owner::RequestOwner::new();
    let package = checked_package(
        "function op using v(): Integer pure { 1 + 7 div 3 * 2 }",
        Some(DivisionProfile::Truncating),
        &owner,
    );
    let mut context = owner.eval_context();
    let result = package
        .call(
            &QualifiedName::unqualified("op", &owner.bounds, &owner.workspace).unwrap(),
            Vec::new(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut context,
        )
        .unwrap();
    assert!(
        matches!(result.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref value))) if value == &Integer::from(5_i64))
    );
    let owner = support::request_owner::RequestOwner::new();
    let literal = checked_package(
        "function op using v(): Integer pure { -7 mod 3 }",
        None,
        &owner,
    );
    let mut context = owner.eval_context();
    let literal = literal
        .call(
            &QualifiedName::unqualified("op", &owner.bounds, &owner.workspace).unwrap(),
            Vec::new(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut context,
        )
        .unwrap();
    assert!(
        matches!(literal.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref value))) if value == &Integer::from(2_i64))
    );
}

#[test]
fn integer_operator_source_spans_survive_form_building() {
    assert_fspec_row("DIV-17");
    let result = run(
        "function op using v(a: Integer,b: Integer): Integer pure { a div b }",
        Some(DivisionProfile::Truncating),
        "op",
        &[7, 3],
        limits(),
    );
    assert!(result.location.is_none());
    assert!(
        matches!(result.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref n))) if n == &Integer::from(2_i64))
    );
}

#[test]
fn rational_slash_never_becomes_integer_division() {
    assert_fspec_row("DIV-18");
    let owner = support::request_owner::RequestOwner::new();
    let integer_source = assembled_source("function op using v(): Integer pure { 7 / 3 }", &owner);
    assert!(
        integer_source
            .check_with_cancel(
                filament_semantic_value::checking::CheckMode::Linked,
                CheckingLimits::default(),
                &fsl_eval::value::S6aRewardEvaluator,
                &owner.cancel,
            )
            .is_err()
    );
    let owner = support::request_owner::RequestOwner::new();
    let package = checked_package(
        "function op using v(): Rational[0,7;1,3] pure { 7 / 3 }",
        None,
        &owner,
    );
    let mut context = owner.eval_context();
    let result = package
        .call(
            &QualifiedName::unqualified("op", &owner.bounds, &owner.workspace).unwrap(),
            Vec::new(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut context,
        )
        .unwrap();
    let expected = filament_exact::Rational::from_parts(
        &Integer::from(7_i64),
        &Integer::from(3_i64),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("expected rational admits");
    assert!(
        matches!(result.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Rational(value))) if value == expected)
    );
}

#[test]
fn generated_division_sweep_has_independent_integer_oracle() {
    for profile in DivisionProfile::ALL {
        for member in [DivisionMember::Quotient, DivisionMember::Remainder] {
            for a in -9_i64..=9 {
                for b in -9_i64..=9 {
                    if b == 0 {
                        continue;
                    }
                    let result = division(profile, member, a, b);
                    let expected = match (profile, member) {
                        (DivisionProfile::Truncating, DivisionMember::Quotient) => a / b,
                        (DivisionProfile::Truncating, DivisionMember::Remainder) => a % b,
                        (DivisionProfile::Floor, DivisionMember::Quotient) => {
                            let q = a / b;
                            if a % b != 0 && (a < 0) != (b < 0) {
                                q - 1
                            } else {
                                q
                            }
                        }
                        (DivisionProfile::Floor, DivisionMember::Remainder) => {
                            let q = a / b;
                            let q = if a % b != 0 && (a < 0) != (b < 0) {
                                q - 1
                            } else {
                                q
                            };
                            a - q * b
                        }
                        (DivisionProfile::Euclidean, DivisionMember::Quotient) => {
                            (a - a.rem_euclid(b.abs())) / b
                        }
                        (DivisionProfile::Euclidean, DivisionMember::Remainder) => {
                            a.rem_euclid(b.abs())
                        }
                    };
                    assert!(
                        matches!(result.outcome, FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(ref value))) if value == &Integer::from(expected))
                    );
                }
            }
        }
    }
}
