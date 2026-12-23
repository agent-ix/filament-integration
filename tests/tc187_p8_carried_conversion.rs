// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original carried conversions preserve values, losses and typed refusals.

#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{
    DecimalType, Integer, Outcome, Quantity, QuantityCarrier, Rational, Refusal, RoundingMode,
    SemanticStop, Stop, Value,
};
use filament_semantic_value::quantity::{ConvertedValue, QuantityTarget, convert_quantity};
use filament_specification::{TestCase, vectors_of};
use fsl_package::CheckedPackage;
use fsl_semantics::{check::PackageDeclarations, model::intake::SelectedModels};
use ix_trace_rs::trace;

const DECLARATIONS: &str =
    "dimension L; unit m : L = rational(1,1); unit inch : L = rational(127,5000) * m;";

fn bind(id: &str, input: &str) {
    let rows: Vec<_> = vectors_of(TestCase::Tc187)
        .filter(|row| row.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!("one public {id}: {rows:?}")
    };
    assert!(row.inputs.contains(input), "{}", row.inputs);
    assert!(!row.expected.is_empty(), "{id} has an expected outcome");
}

fn rational_integer(value: i64, owner: &support::request_owner::RequestOwner) -> Rational {
    Rational::from_parts(
        &Integer::from(value),
        &Integer::from(1_i64),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("integer rational construction admits")
}

fn checked(
    carrier: &str,
    operand: &str,
    owner: &support::request_owner::RequestOwner,
) -> (
    CheckedPackage,
    filament_exact::UnitId,
    filament_exact::UnitId,
) {
    let source_text = format!(
        "language \"ix:native\" edition \"1-draft\"; profile v = \"filament.value.complete/v1\"; {DECLARATIONS} function observe using v(): Quantity<m,{carrier}> pure {{ convert<Quantity<m,{carrier}>>({operand}) }}"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "carried-conversion"),
        "carried.native",
        source_text.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("original conversion parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original conversion forms");
    let declarations = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "agent-ix/carried-conversion".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original conversion assembles");
    let declared = |name: &str| {
        let matches = declarations
            .nominal_spans
            .iter()
            .filter(|(_, span)| &source_text[span.start..span.end] == name)
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        let [key] = matches.as_slice() else {
            panic!("one declared unit {name}");
        };
        declarations
            .units
            .unit(key.clone())
            .expect("admitted unit")
            .id()
            .clone()
    };
    let m = declared("m");
    let inch = declared("inch");
    let graph = declarations
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            filament_semantic_value::checking::CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("original conversion checks");
    (CheckedPackage::link(graph), m, inch)
}

fn decimal_type(
    bound: i64,
    scale: u64,
    mode: RoundingMode,
    owner: &support::request_owner::RequestOwner,
) -> DecimalType {
    DecimalType::from_bounds(
        Integer::from(-bound),
        Integer::from(bound),
        scale,
        scale,
        mode,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("decimal type construction admits")
    .expect("well formed target")
}

fn source_evaluation(
    package: &CheckedPackage,
    owner: &support::request_owner::RequestOwner,
) -> filament_eval::Evaluation {
    use fsl_eval::value::CheckedPackageEvaluation;
    let mut context = owner.eval_context();
    let evaluation = package
        .call(
            &fsl_foundation::QualifiedName::unqualified("observe", &owner.bounds, &owner.workspace)
                .expect("authored name"),
            Vec::new(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut context,
        )
        .expect("original source call");
    evaluation
}

fn native_outcome(
    package: &CheckedPackage,
    input: &Quantity,
    m: &filament_exact::UnitId,
    target: DecimalType,
    owner: &support::request_owner::RequestOwner,
) -> Outcome<filament_semantic_value::quantity::Conversion> {
    let units = package.checker_record().scope().types().units();
    convert_quantity(
        units.resolve(input).expect("original source unit"),
        units.get(m.clone()).expect("original target unit"),
        &QuantityTarget::Carried(QuantityCarrier::Decimal(target)),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("well typed conversion")
}

#[trace("TC-112", "FSpec-TC-187")]
#[test]
fn u07_carried_exact_and_nearest_even_preserve_loss() {
    bind("U07", "1 in");
    for (mode, name) in [
        (RoundingMode::Exact, "exact"),
        (RoundingMode::NearestEven, "nearest-even"),
    ] {
        let owner = support::request_owner::RequestOwner::new();
        let target = decimal_type(100, 2, mode, &owner);
        let (package, m, inch) =
            checked(&format!("Decimal[-100,100;2,2;{name}]"), "1 inch", &owner);
        let input = Quantity::new(rational_integer(1, &owner), inch);
        let native = native_outcome(&package, &input, &m, target, &owner);
        let source_eval = source_evaluation(&package, &owner);
        let FamilyOutcome::Evaluated(source) = source_eval.outcome else {
            panic!("original conversion family outcome");
        };
        match mode {
            RoundingMode::Exact => {
                assert!(matches!(
                    native,
                    Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                        Refusal::InexactConversion { .. }
                    )))
                ));
                assert!(matches!(
                    source,
                    Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                        Refusal::InexactConversion { .. }
                    )))
                ));
            }
            RoundingMode::NearestEven => {
                let Outcome::Completed(conversion) = native else {
                    panic!("{native:?}")
                };
                let ConvertedValue::Decimal(result) = conversion.value() else {
                    panic!("decimal carrier")
                };
                assert_eq!(
                    result.value().representation().coefficient(),
                    &Integer::from(3_i64)
                );
                assert_eq!(result.value().representation().scale(), 2);
                let loss = result.loss().expect("rounding loss");
                assert_eq!(loss.exact_numerator(), &Integer::from(127_i64));
                assert_eq!(
                    loss.exact_denominator(&owner.bounds, &owner.workspace)
                        .expect("denominator funded"),
                    Integer::from(5000_i64)
                );
                let Outcome::Completed(Value::Quantity(quantity)) = source else {
                    panic!("{source:?}")
                };
                assert_eq!(quantity.magnitude().numerator(), &Integer::from(3_i64));
                assert_eq!(quantity.magnitude().denominator(), &Integer::from(100_i64));
                assert_eq!(source_eval.losses.len(), 1);
                let body = package
                    .checker_record()
                    .checked()
                    .functions()
                    .function_by_identity(
                        &package
                            .checker_record()
                            .function_identity("observe")
                            .unwrap(),
                    )
                    .unwrap()
                    .body();
                assert_eq!(&source_eval.losses[0].location, body.location());
            }
            _ => unreachable!("only exact and nearest-even modes are exercised"),
        }
    }
}

#[trace("TC-112", "FSpec-TC-187")]
#[test]
fn u08_carried_domain_boundaries_preserve_values_and_refusals() {
    bind("U08", "[-2,2]");
    for n in [-2_i64, 2, -3, 3] {
        let operand = format!("{n} m");
        let owner = support::request_owner::RequestOwner::new();
        let target = decimal_type(2, 0, RoundingMode::Exact, &owner);
        let (package, m, _) = checked("Decimal[-2,2;0,0;exact]", &operand, &owner);
        let input = Quantity::new(rational_integer(n, &owner), m.clone());
        let native = native_outcome(&package, &input, &m, target, &owner);
        let source_eval = source_evaluation(&package, &owner);
        let FamilyOutcome::Evaluated(source) = source_eval.outcome else {
            panic!("original conversion family outcome");
        };
        if n.abs() <= 2 {
            let Outcome::Completed(conversion) = native else {
                panic!("{native:?}")
            };
            let ConvertedValue::Decimal(value) = conversion.value() else {
                panic!("decimal carrier")
            };
            assert_eq!(
                value
                    .value()
                    .normalized()
                    .to_rational(&owner.bounds, &owner.workspace)
                    .expect("normalized rational funded"),
                rational_integer(n, &owner)
            );
            assert!(matches!(source, Outcome::Completed(Value::Quantity(_))));
        } else {
            assert!(matches!(
                native,
                Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                    Refusal::DecimalOutOfDomain { .. }
                )))
            ));
            assert!(matches!(
                source,
                Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                    Refusal::DecimalOutOfDomain { .. }
                )))
            ));
        }
    }
}
