// SPDX-License-Identifier: AGPL-3.0-or-later
//! TC-185 decimal qualification, composed through FSL and the exact kernel.
//!
//! FSpec owns the vector identities. The assertions below execute each
//! vector; they do not derive expected behavior by parsing its prose.

use filament_eval::FamilyOutcome;
use filament_exact::{
    Decimal, DecimalOperation, DecimalResult, DecimalType, IllTypedCause, Integer, LimitKind,
    Needed, OrderedOperands, OrderingOperator, Outcome, Rational, Refusal, RoundingMode,
    SemanticStop, Stop, Undefined, Value, ValueLimits, evaluate_decimal, order_numbers,
    planned_equality,
};
use filament_semantic_value::supplied_stop::{SuppliedCause, SuppliedLimitKind};
use filament_semantic_value::{call::InputRefusal, checking::CheckingLimits, loss::ValueLoss};
use filament_specification::{TestCase, vectors_of};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::{CheckCause, Obligation, PackageDeclarations, SemanticCheckRefusal},
    model::{intake::SelectedModels, object_environment::ObjectEnvironment},
};
use ix_trace_rs::trace;

#[path = "support/mod.rs"]
mod support;

const UNLIMITED: ValueLimits = ValueLimits {
    integer_bits: u64::MAX,
    decimal_digits: u64::MAX,
    scale_expansion: u64::MAX,
    text_input_bytes: u64::MAX,
    text_scalars: u64::MAX,
    normalized_scalars: u64::MAX,
    unit_edges: u64::MAX,
    value_occurrences: u64::MAX,
};

fn decimal(coefficient: i64, scale: u32) -> Decimal {
    let owner = support::request_owner::RequestOwner::new();
    Decimal::from_coefficient(
        Integer::from(coefficient),
        scale,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("authored decimal admits")
}

fn target(lower: i64, upper: i64, first: u64, last: u64, mode: RoundingMode) -> DecimalType {
    let owner = support::request_owner::RequestOwner::new();
    DecimalType::from_bounds(
        Integer::from(lower),
        Integer::from(upper),
        first,
        last,
        mode,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("target construction is bounded")
    .expect("the target is well formed")
}

fn decimal_type_result(
    lower: i64,
    upper: i64,
    first: u64,
    last: u64,
    mode: RoundingMode,
) -> Result<Result<DecimalType, filament_exact::IllTyped>, Stop> {
    let owner = support::request_owner::RequestOwner::new();
    DecimalType::from_bounds(
        Integer::from(lower),
        Integer::from(upper),
        first,
        last,
        mode,
        &owner.bounds,
        &owner.workspace,
    )
}

fn exact_denominator(loss: &filament_exact::DecimalLoss) -> Integer {
    let owner = support::request_owner::RequestOwner::new();
    loss.exact_denominator(&owner.bounds, &owner.workspace)
        .expect("exact denominator admits")
}

fn copy_decimal(value: &Decimal) -> Decimal {
    let owner = support::request_owner::RequestOwner::new();
    value
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("copy authored decimal")
}

fn copy_rational(value: &Rational) -> Rational {
    let owner = support::request_owner::RequestOwner::new();
    value
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("copy authored rational")
}

fn contains(ty: &DecimalType, value: &Decimal) -> bool {
    let owner = support::request_owner::RequestOwner::new();
    match value
        .representation()
        .to_rational(&owner.bounds, &owner.workspace)
        .and_then(|rational| ty.place(&rational, &owner.bounds, &owner.workspace))
    {
        Ok(_) => true,
        Err(Stop::Semantic(SemanticStop::Refused(Refusal::DecimalOutOfDomain { .. })))
        | Err(Stop::Semantic(SemanticStop::Refused(Refusal::InexactDecimal { .. }))) => false,
        Err(stop) => panic!("membership decision stopped unexpectedly: {stop:?}"),
    }
}

fn decimal_result(outcome: Outcome<DecimalResult>, coefficient: i64, scale: u32, has_loss: bool) {
    let Outcome::Completed(result) = outcome else {
        panic!("expected a decimal result, got {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(coefficient, scale).representation()
    );
    assert_eq!(result.loss().is_some(), has_loss);
}

fn rt(
    operation: DecimalOperation<'_>,
    ty: &DecimalType,
    limits: ValueLimits,
) -> Outcome<DecimalResult> {
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    evaluate_decimal(operation, ty, &owner.bounds, &owner.workspace)
}

/// A direct FSL function call. Parameters keep operand construction outside
/// the measured operation; FSL charges one extra `function.call` work unit.
fn qsl_binary_call(
    operator: &str,
    left_type: &str,
    right_type: &str,
    result_type: &str,
    left: Decimal,
    right: Decimal,
    limits: ValueLimits,
) -> Result<filament_eval::Evaluation, filament_eval::CallFailure> {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function f using v(a: {left_type}, b: {right_type}): {result_type} pure {{ a {operator} b }}\n"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir669-decimal"),
        "decimal.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses the decimal function");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds the decimal function");
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    let source_owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &source_owner.bounds,
        &source_owner.workspace,
    )
    .expect("S3 assembles the decimal function")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("S4 checks the decimal function");
    let package = CheckedPackage::link(graph);
    let mut context = owner.eval_context();
    package.call(
        &QualifiedName::unqualified("f", &source_owner.bounds, &source_owner.workspace)
            .expect("f is an identifier"),
        vec![Value::Decimal(left), Value::Decimal(right)],
        &ObjectEnvironment::default(),
        &mut context,
    )
}

fn qsl_binary(
    operator: &str,
    left_type: &str,
    right_type: &str,
    result_type: &str,
    left: Decimal,
    right: Decimal,
    limits: ValueLimits,
) -> (Outcome<Value>, Vec<ValueLoss>) {
    let evaluation = qsl_binary_call(
        operator,
        left_type,
        right_type,
        result_type,
        left,
        right,
        limits,
    )
    .expect("S6a calls the decimal function");
    let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
        panic!("expected a kernel outcome, got {:?}", evaluation.outcome);
    };
    let losses = evaluation
        .losses
        .into_iter()
        .map(|loss| loss.loss)
        .collect();
    (outcome, losses)
}

fn qsl_convert(
    input_type: &str,
    result_type: &str,
    input: Value,
    limits: ValueLimits,
) -> (Outcome<Value>, Vec<ValueLoss>) {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function f using v(a: {input_type}): {result_type} pure {{ convert<{result_type}>(a) }}\n"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir669-decimal-convert"),
        "decimal.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses decimal conversion");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds decimal conversion");
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    let source_owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &source_owner.bounds,
        &source_owner.workspace,
    )
    .expect("S3 assembles decimal conversion")
    .check(
        // These vectors compare runtime decimal conversion, including results
        // outside the target range. Kernel mode leaves range obligations to
        // evaluation; Linked mode rejects the unproved range before the
        // runtime path is exercised.
        filament_semantic_value::checking::CheckMode::Kernel,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("S4 checks decimal conversion");
    let package = CheckedPackage::link(graph);
    let mut context = owner.eval_context();
    let evaluation = package
        .call(
            &QualifiedName::unqualified("f", &source_owner.bounds, &source_owner.workspace)
                .expect("f is an identifier"),
            vec![input],
            &ObjectEnvironment::default(),
            &mut context,
        )
        .expect("S6a calls decimal conversion");
    let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
        panic!("expected a kernel outcome, got {:?}", evaluation.outcome);
    };
    let losses = evaluation
        .losses
        .into_iter()
        .map(|loss| loss.loss)
        .collect();
    (outcome, losses)
}

fn qsl_decimal_literal(
    body: &str,
    result_type: &str,
    limits: ValueLimits,
) -> Result<(Outcome<Value>, Vec<ValueLoss>), Vec<SemanticCheckRefusal>> {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function f using v(): {result_type} pure {{ {body} }}\n"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir669-decimal-literals"),
        "decimal.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses Decimal literal source");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds Decimal literal source");
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    let source_owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &source_owner.bounds,
        &source_owner.workspace,
    )
    .expect("S3 assembles Decimal literal source")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )?;
    let package = CheckedPackage::link(graph);
    let mut context = owner.eval_context();
    let evaluation = package
        .call(
            &QualifiedName::unqualified("f", &source_owner.bounds, &source_owner.workspace)
                .expect("f is an identifier"),
            Vec::new(),
            &ObjectEnvironment::default(),
            &mut context,
        )
        .expect("S6a calls Decimal literal function");
    let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
        panic!("expected a kernel outcome, got {:?}", evaluation.outcome);
    };
    let losses = evaluation
        .losses
        .into_iter()
        .map(|loss| loss.loss)
        .collect();
    Ok((outcome, losses))
}

fn literal_division_agreement(
    body: &str,
    result_type: &str,
    left: &Decimal,
    right: &Decimal,
    target: &DecimalType,
    limits: ValueLimits,
) {
    let kernel = rt(DecimalOperation::Divide(left, right), target, limits);
    let (qsl, losses) = qsl_decimal_literal(body, result_type, limits)
        .expect("S4 admits same-type nonzero Decimal literal division");
    if !matches!(qsl, Outcome::Completed(_)) {
        assert!(losses.is_empty(), "noncompleted division retains no loss");
    }
    assert_decimal_agreement(kernel, qsl, &losses);
}

fn conversion_agreement(input: Decimal, input_type: &str, result_type: &str, target: &DecimalType) {
    conversion_agreement_limited(input, input_type, result_type, target, UNLIMITED);
}

fn conversion_agreement_limited(
    input: Decimal,
    input_type: &str,
    result_type: &str,
    target: &DecimalType,
    limits: ValueLimits,
) {
    let kernel = rt(DecimalOperation::Round(&input), target, limits);
    let (qsl, losses) = qsl_convert(input_type, result_type, Value::Decimal(input), limits);
    assert_decimal_agreement(kernel, qsl, &losses);
}

fn agreement(
    operator: &str,
    left_type: &str,
    right_type: &str,
    result_type: &str,
    left: Decimal,
    right: Decimal,
    target: &DecimalType,
    limits: ValueLimits,
) {
    let operation = match operator {
        "+" => DecimalOperation::Add(&left, &right),
        "*" => DecimalOperation::Multiply(&left, &right),
        "/" => DecimalOperation::Divide(&left, &right),
        other => panic!("unsupported decimal operation {other}"),
    };
    let kernel = rt(operation, target, limits);
    let (qsl, losses) = qsl_binary(
        operator,
        left_type,
        right_type,
        result_type,
        left,
        right,
        limits,
    );
    assert_decimal_agreement(kernel, qsl, &losses);
}

fn assert_decimal_agreement(
    kernel: Outcome<DecimalResult>,
    qsl: Outcome<Value>,
    losses: &[ValueLoss],
) {
    match (kernel, qsl) {
        (Outcome::Completed(expected), Outcome::Completed(Value::Decimal(actual))) => {
            assert_eq!(actual.representation(), expected.value().representation());
            match expected.loss() {
                Some(loss) => {
                    assert!(matches!(losses, [ValueLoss::Decimal(actual)] if actual == loss))
                }
                None => assert!(losses.is_empty()),
            }
        }
        (
            Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(expected))),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(actual))),
        ) => assert_eq!(actual, expected),
        (
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(expected))),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(actual))),
        ) => assert_eq!(actual, expected),
        (Outcome::Stopped(expected), Outcome::Stopped(actual)) => assert_eq!(actual, expected),
        (expected, actual) => {
            panic!("FSL/RT decimal disagreement: RT {expected:?}, FSL {actual:?}")
        }
    }
}

#[trace("TC-185", "FR-140", "IT-017-SC-02", "IT-017-SC-03", "IT-017-SC-04")]
#[test]
fn tc185_decimal_vectors() {
    let mut seen = std::collections::BTreeSet::new();
    for vector in vectors_of(TestCase::Tc185) {
        assert!(
            seen.insert(vector.id),
            "duplicate FSpec vector {}",
            vector.id
        );
        match vector.id {
            "D01" => d01(),
            "D02" => d02(),
            "D03" => d03(),
            // Shared-type literal source preserves the original RT oracle.
            "D04" => d04(),
            // Shared-type literals admit exact and rounded thirds.
            "D05" => d05(),
            // QSL-1393 PENDING: zero divisor requires kernel-mode source.
            "D06" => d06(),
            "D07" => d07(),
            "D08" => d08(),
            // Nonzero literals preserve the authored scalar charge prefix.
            "D09" => d09(),
            "D10" => d10(),
            "D11" => d11(),
            // QSL-1393 PENDING: linked S4 cannot check unguarded divide.
            "D12" => d12_rt_only(),
            // Evaluator-boundary row: 1.50 is outside the result type;
            // D26 is the source-admitted counterpart.
            "D13" => d13_rt_only(),
            // Exact-mode literal division preserves refusal and denial accounting.
            "D14" => d14(),
            // QSL-1393 PENDING: zero divisor requires kernel-mode source.
            "D15" => d15(),
            "D16" => d16(),
            // Literal division retains the authored operand representation.
            "D17" => d17(),
            // Evaluator-boundary row: 1.234 exceeds the result scale;
            // D27 is the source-admitted counterpart.
            "D18" => d18_rt_only(),
            "D19" => d19(),
            "D20" => d20(),
            "D21" => d21(),
            "D22" => d22(),
            "D23" => d23(),
            "D24" => d24(),
            // Literal and named Decimal admission/refusal execute at S4.
            "D25" => d25(),
            // Authored literal source and retained-operand RT oracles agree at S6a.
            "D26" => d26(),
            // Authored literal source and RT division/denial agree at S6a.
            "D27" => d27(),
            // Two literal sources refuse at S4; the D26 counterpart is admitted.
            "D28" => d28(),
            "D29" => d29(),
            other => panic!("unimplemented TC-185 vector {other}"),
        }
    }
    assert!(!seen.is_empty(), "FSpec TC-185 offers no vectors");
}

fn limits(
    bits: u64,
    digits: u64,
    scale: u64,
    occurrences: u64,
    _work: u64,
    _results: u64,
) -> ValueLimits {
    ValueLimits {
        integer_bits: bits,
        decimal_digits: digits,
        scale_expansion: scale,
        text_input_bytes: 0,
        text_scalars: 0,
        normalized_scalars: 0,
        unit_edges: 0,
        value_occurrences: occurrences,
    }
}

fn d01() {
    let left = decimal(10, 1);
    let right = decimal(100, 2);
    assert_eq!(left.normalized(), decimal(1, 0).representation());
    assert_eq!(right.normalized(), left.normalized());
    assert_ne!(left.representation(), right.representation());
    let owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
    assert_eq!(
        planned_equality(
            &Value::Decimal(copy_decimal(&left)),
            &Value::Decimal(copy_decimal(&right)),
            &owner.bounds,
            &owner.workspace,
        ),
        Outcome::Completed(true)
    );
    let (outcome, losses) = qsl_binary(
        "=",
        "Decimal[0,1000;0,2;exact]",
        "Decimal[0,1000;0,2;exact]",
        "Boolean",
        left,
        right,
        UNLIMITED,
    );
    assert!(matches!(outcome, Outcome::Completed(Value::Boolean(true))));
    assert!(losses.is_empty());
}

fn d02() {
    let left = decimal(125, 2);
    let right = decimal(75, 2);
    let ty = target(0, 1000, 0, 2, RoundingMode::Exact);
    let outcome = rt(DecimalOperation::Add(&left, &right), &ty, UNLIMITED);
    let Outcome::Completed(result) = outcome else {
        panic!("D02 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(200, 2).representation()
    );
    assert_eq!(result.value().normalized(), decimal(2, 0).representation());
    assert!(result.loss().is_none());
    agreement(
        "+",
        "Decimal[0,1000;0,2;exact]",
        "Decimal[0,1000;0,2;exact]",
        "Decimal[0,1000;0,2;exact]",
        left,
        right,
        &ty,
        UNLIMITED,
    );
}

fn d03() {
    let expectations = [
        (RoundingMode::TowardZero, 2, -2),
        (RoundingMode::TowardPositive, 3, -2),
        (RoundingMode::TowardNegative, 2, -3),
        (RoundingMode::NearestEven, 2, -2),
        (RoundingMode::NearestAway, 3, -3),
    ];
    for (mode, positive, negative) in expectations {
        let ty = target(-9, 9, 0, 0, mode);
        for (operand, coefficient) in [(decimal(25, 1), positive), (decimal(-25, 1), negative)] {
            let outcome = rt(DecimalOperation::Round(&operand), &ty, UNLIMITED);
            let Outcome::Completed(result) = outcome else {
                panic!("rounding should complete: {outcome:?}");
            };
            assert_eq!(
                result.value().representation(),
                decimal(coefficient, 0).representation()
            );
            let loss = result.loss().expect("nonzero discarded digit records loss");
            assert_eq!(
                loss.exact_numerator(),
                &Integer::from(if coefficient < 0 { -5_i64 } else { 5_i64 })
            );
            assert_eq!(exact_denominator(loss), Integer::from(2_i64));
            assert_eq!(loss.rounded_coefficient(), &Integer::from(coefficient));
            assert_eq!(loss.rounded_scale(), 0);
            assert_eq!(loss.mode(), mode);
            conversion_agreement(
                operand,
                "Decimal[-25,25;1,1;exact]",
                &format!("Decimal[-9,9;0,0;{}]", mode.as_str()),
                &ty,
            );
        }
    }
    let ty = target(-9, 9, 0, 0, RoundingMode::Exact);
    for operand in [decimal(25, 1), decimal(-25, 1)] {
        assert!(matches!(
            rt(DecimalOperation::Round(&operand), &ty, UNLIMITED),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::InexactDecimal { .. }
            )))
        ));
    }
    d03_exact_fsl_agreement();
}

fn d04() {
    let left = decimal(1, 0);
    let right = decimal(8, 0);
    let ty = target(0, 1000, 3, 3, RoundingMode::Exact);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &ty, UNLIMITED),
        125,
        3,
        false,
    );
    // Scale-three membership of 8 requires coefficient 8000. The source
    // admits both operands while the independent RT oracle keeps its type.
    literal_division_agreement(
        "decimal(1,0) / decimal(8,0)",
        "Decimal[0,8000;3,3;exact]",
        &left,
        &right,
        &ty,
        UNLIMITED,
    );
}

fn d05() {
    let left = decimal(1, 0);
    let right = decimal(3, 0);
    let exact = target(-1000, 1000, 0, 2, RoundingMode::Exact);
    assert!(matches!(
        rt(DecimalOperation::Divide(&left, &right), &exact, UNLIMITED),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::InexactDecimal { .. }
        )))
    ));
    let rounded = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    let outcome = rt(DecimalOperation::Divide(&left, &right), &rounded, UNLIMITED);
    let Outcome::Completed(result) = outcome else {
        panic!("third rounds: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(33, 2).representation()
    );
    let loss = result.loss().expect("third records loss");
    assert_eq!(loss.exact_numerator(), &Integer::from(1_i64));
    assert_eq!(exact_denominator(loss), Integer::from(3_i64));
    assert_eq!(loss.rounded_coefficient(), &Integer::from(33_i64));
    assert_eq!(loss.rounded_scale(), 2);
    assert_eq!(loss.mode(), RoundingMode::NearestEven);
    for (result_type, ty) in [
        ("Decimal[-1000,1000;0,2;exact]", &exact),
        ("Decimal[-1000,1000;0,2;nearest-even]", &rounded),
    ] {
        literal_division_agreement(
            "decimal(1,0) / decimal(3,0)",
            result_type,
            &left,
            &right,
            ty,
            UNLIMITED,
        );
    }
}

fn d06() {
    let left = decimal(1, 0);
    let right = decimal(0, 3);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    assert_eq!(
        rt(DecimalOperation::Divide(&left, &right), &ty, UNLIMITED),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero
        )))
    );
}

fn d07() {
    let operand = decimal(25, 1);
    let ty = target(-2, 2, 0, 0, RoundingMode::NearestAway);
    let outcome = rt(DecimalOperation::Round(&operand), &ty, UNLIMITED);
    assert!(matches!(
        outcome,
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::DecimalOutOfDomain { .. }
        )))
    ));
    d07_fsl_agreement();
}

fn d08() {
    let ty = target(-2, 2, 0, 0, RoundingMode::Exact);
    for coefficient in [-2, 2] {
        let value = decimal(coefficient, 0);
        decimal_result(
            rt(DecimalOperation::Round(&value), &ty, UNLIMITED),
            coefficient,
            0,
            false,
        );
    }
    for coefficient in [-3, 3] {
        let value = decimal(coefficient, 0);
        assert!(matches!(
            rt(DecimalOperation::Round(&value), &ty, UNLIMITED),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::DecimalOutOfDomain { .. }
            )))
        ));
    }
    d08_fsl_agreement();
}

fn d09() {
    let left = decimal(1, 0);
    let right = decimal(3, 0);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    let exact_limits = limits(8, 3, 2, 2, 5, 1);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &ty, exact_limits),
        33,
        2,
        true,
    );

    literal_division_agreement(
        "decimal(1,0) / decimal(3,0)",
        "Decimal[-1000,1000;0,2;nearest-even]",
        &left,
        &right,
        &ty,
        exact_limits,
    );
    let bounded = limits(1, 3, 2, 2, 0, 0);
    assert!(matches!(
        rt(DecimalOperation::Divide(&left, &right), &ty, bounded),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        })
    ));
}

fn d10() {
    for (lo, hi, first, last) in [(3_i64, 2_i64, 0, 0), (0, 9, 2, 1), (0, 9, 0, 4_294_967_296)] {
        assert!(
            decimal_type_result(lo, hi, first, last, RoundingMode::Exact)
                .expect("bounded malformed type check")
                .is_err()
        );
        assert!(!qsl_type_admitted(lo, hi, first, last));
    }
    for (lo, hi, first, last) in [(2_i64, 2_i64, 1, 1), (0, 9, 0, 4_294_967_295)] {
        assert!(
            decimal_type_result(lo, hi, first, last, RoundingMode::Exact)
                .expect("bounded valid type check")
                .is_ok()
        );
        assert!(qsl_type_admitted(lo, hi, first, last));
    }
}

fn qsl_type_admitted(lo: i64, hi: i64, first: u64, last: u64) -> bool {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         type T = Decimal[{lo},{hi};{first},{last};exact];\n\
         function f using v(a: T): T pure {{ a }}\n"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir669-d10"),
        "decimal.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses D10 type declaration");
    assert!(
        parsed.is_admissible(),
        "D10 syntax: {:?}",
        parsed.diagnostics()
    );
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds D10 type declaration");
    let owner = support::request_owner::RequestOwner::new();
    let declarations = match PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    ) {
        Ok(declarations) => declarations,
        Err(refusal) => {
            assert!(
                refusal
                    .errors()
                    .iter()
                    .all(|error| error.cause.code() == fsl_foundation::diagnostic::Code::IllTyped),
                "D10 S3 must refuse as ill_typed: {refusal:?}"
            );
            return false;
        }
    };
    match declarations.check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    ) {
        Ok(_) => true,
        Err(refusals) => {
            assert!(!refusals.is_empty());
            assert!(
                refusals
                    .iter()
                    .all(|refusal| refusal.cause.code()
                        == fsl_foundation::diagnostic::Code::IllTyped),
                "D10 must refuse as ill_typed: {refusals:?}"
            );
            false
        }
    }
}

fn qsl_membership(type_spelling: &str, value: Decimal) -> bool {
    qsl_membership_limited(type_spelling, value, UNLIMITED)
}

fn qsl_membership_limited(type_spelling: &str, value: Decimal, limits: ValueLimits) -> bool {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function f using v(a: {type_spelling}): {type_spelling} pure {{ a }}\n"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir669-decimal-membership"),
        "decimal.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses membership function");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds membership function");
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    let source_owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &source_owner.bounds,
        &source_owner.workspace,
    )
    .expect("S3 assembles membership function")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("S4 checks membership function");
    let package = CheckedPackage::link(graph);
    let mut context = owner.eval_context();
    match package.call(
        &QualifiedName::unqualified("f", &source_owner.bounds, &source_owner.workspace)
            .expect("f is an identifier"),
        vec![Value::Decimal(copy_decimal(&value))],
        &ObjectEnvironment::default(),
        &mut context,
    ) {
        Ok(evaluation) => {
            let FamilyOutcome::Evaluated(Outcome::Completed(Value::Decimal(actual))) =
                evaluation.outcome
            else {
                panic!("member did not retain a decimal: {:?}", evaluation.outcome);
            };
            assert_eq!(actual.representation(), value.representation());
            true
        }
        Err(filament_eval::CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 })) => {
            false
        }
        other => panic!("unexpected decimal membership result: {other:?}"),
    }
}

fn d11() {
    let wide = target(0, 10_000, 2, 2, RoundingMode::Exact);
    for value in [
        decimal(1, 0),
        decimal(11, 1),
        decimal(1000, 3),
        decimal(9999, 2),
    ] {
        assert!(contains(&wide, &value));
        assert!(qsl_membership("Decimal[0,10000;2,2;exact]", value));
    }
    let narrow = target(0, 9999, 2, 2, RoundingMode::Exact);
    assert!(!contains(&narrow, &decimal(100, 0)));
    assert!(contains(&narrow, &decimal(9999, 2)));
    assert!(!qsl_membership(
        "Decimal[0,9999;2,2;exact]",
        decimal(100, 0)
    ));
    assert!(qsl_membership(
        "Decimal[0,9999;2,2;exact]",
        decimal(9999, 2)
    ));
    assert!(!contains(
        &target(-9, 9, 0, 2, RoundingMode::Exact),
        &decimal(1, 3)
    ));
    assert!(!qsl_membership("Decimal[-9,9;0,2;exact]", decimal(1, 3)));
    assert_eq!(
        contains(&wide, &decimal(1, 0)),
        contains(&wide, &decimal(1000, 3))
    );
}

fn d12_rt_only() {
    let left = decimal(1, 0);
    let right = decimal(3, 0);
    let wide = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &wide, UNLIMITED),
        33,
        2,
        true,
    );

    let narrow = target(-10, 10, 0, 2, RoundingMode::NearestEven);
    assert!(matches!(
        rt(DecimalOperation::Divide(&left, &right), &narrow, UNLIMITED),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::DecimalOutOfDomain { .. }
        )))
    ));
}

fn d13_rt_only() {
    let left = decimal(150, 2);
    let right = decimal(2, 0);
    for mode in [RoundingMode::TowardZero, RoundingMode::Exact] {
        let ty = target(-9, 9, 0, 0, mode);
        let base = limits(10, 4, 2, 2, 4, 1);
        decimal_result(
            rt(DecimalOperation::Multiply(&left, &right), &ty, base),
            3,
            0,
            false,
        );

        // Only the checked value is charged to integer_bits, so the wider
        // intermediate product does not stop; the one-bit result ceiling does.
        let short_bits = ValueLimits {
            integer_bits: 1,
            ..base
        };
        assert!(matches!(
            rt(DecimalOperation::Multiply(&left, &right), &ty, short_bits),
            Outcome::Stopped(Stop::ValueLimit {
                limit: LimitKind::IntegerBits,
                ..
            })
        ));
    }
}

fn d14() {
    let left = decimal(1, 0);
    let right = decimal(3, 0);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::Exact);
    let base = limits(8, 3, 2, 2, 3, 1);
    let outcome = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    assert!(matches!(
        outcome,
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::InexactDecimal { .. }
        )))
    ));
    literal_division_agreement(
        "decimal(1,0) / decimal(3,0)",
        "Decimal[-1000,1000;0,2;exact]",
        &left,
        &right,
        &ty,
        base,
    );
}

fn d15() {
    let left = decimal(1, 0);
    let zero = decimal(0, 3);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    let base = limits(8, 3, 2, 2, 1, 1);
    let outcome = rt(DecimalOperation::Divide(&left, &zero), &ty, base);
    assert_eq!(
        outcome,
        Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero
        )))
    );
}

fn d16() {
    let value = decimal(25, 1);
    let ty = target(-2, 2, 0, 0, RoundingMode::NearestAway);
    let base = limits(5, 2, 1, 1, 4, 0);
    let outcome = rt(DecimalOperation::Round(&value), &ty, base);
    assert!(matches!(
        outcome,
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::DecimalOutOfDomain { .. }
        )))
    ));
    d16_fsl_agreement();
}

fn d17() {
    let left = decimal(100, 2);
    let right = decimal(1, 0);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::Exact);
    let base = limits(7, 3, 1, 2, 4, 1);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &ty, base),
        100,
        2,
        false,
    );
    literal_division_agreement(
        "decimal(100,2) / decimal(1,0)",
        "Decimal[-1000,1000;0,2;exact]",
        &left,
        &right,
        &ty,
        base,
    );
}

fn d18_rt_only() {
    let left = decimal(1234, 3);
    let right = decimal(2, 0);
    let ty = target(-1000, 1000, 0, 1, RoundingMode::NearestEven);
    let base = limits(11, 4, 2, 2, 5, 1);
    let outcome = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    let Outcome::Completed(result) = outcome else {
        panic!("D18 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(6, 1).representation()
    );
    let loss = result.loss().expect("D18 rounds");
    assert_eq!(loss.exact_numerator(), &Integer::from(617_i64));
    assert_eq!(exact_denominator(loss), Integer::from(1000_i64));

    assert!(matches!(
        rt(
            DecimalOperation::Divide(&left, &right),
            &ty,
            ValueLimits {
                scale_expansion: 1,
                ..base
            }
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::ScaleExpansion,
            ..
        })
    ));
}

fn d19() {
    let ty = target(
        0,
        10,
        u64::from(u32::MAX),
        u64::from(u32::MAX),
        RoundingMode::Exact,
    );
    // Membership admits the alignment distance against scale_expansion but
    // materializes no power of ten.
    let wide = ValueLimits {
        scale_expansion: u64::from(u32::MAX),
        ..support::request_owner::test_value_limits()
    };
    let qsl_type = "Decimal[0,10;4294967295,4294967295;exact]";
    for (value, member) in [(decimal(0, 0), true), (decimal(1, 0), false)] {
        let owner = support::request_owner::RequestOwner::with_limits(wide);
        assert_eq!(
            ty.try_contains(&value, &owner.bounds, &owner.workspace)
                .expect("membership decides under the wide ceiling"),
            member
        );
        assert_eq!(qsl_membership_limited(qsl_type, value, wide), member);
    }
    // FR-418 behaviour 15: placement admits the type's maximum scale first.
    let owner = support::request_owner::RequestOwner::new();
    let placed = decimal(0, 0)
        .representation()
        .to_rational(&owner.bounds, &owner.workspace)
        .and_then(|rational| ty.place(&rational, &owner.bounds, &owner.workspace))
        .map(|_| ());
    assert!(matches!(
        placed,
        Err(Stop::ValueLimit {
            limit: LimitKind::ScaleExpansion,
            ..
        })
    ));
}

fn ordering(
    left: Decimal,
    right: Decimal,
    qsl_type: &str,
    base: ValueLimits,
    short_bits: u64,
    _expected_bits: u64,
    _consumed_bits: u64,
) {
    let owner = support::request_owner::RequestOwner::with_limits(base);
    assert_eq!(
        order_numbers(
            OrderingOperator::Less,
            OrderedOperands::Decimals(&left, &right),
            &owner.bounds,
            &owner.workspace,
        ),
        Outcome::Completed(true)
    );
    let (qsl, losses) = qsl_binary(
        "<",
        qsl_type,
        qsl_type,
        "Boolean",
        copy_decimal(&left),
        copy_decimal(&right),
        base,
    );
    assert!(matches!(qsl, Outcome::Completed(Value::Boolean(true))));
    assert!(losses.is_empty());
    let short_limits = ValueLimits {
        integer_bits: short_bits,
        ..base
    };
    let short_owner = support::request_owner::RequestOwner::with_limits(short_limits);
    let kernel_short = order_numbers(
        OrderingOperator::Less,
        OrderedOperands::Decimals(&left, &right),
        &short_owner.bounds,
        &short_owner.workspace,
    );
    let Outcome::Stopped(kernel_stop) = &kernel_short else {
        panic!("ordering runtime must stop at arithmetic: {kernel_short:?}");
    };
    assert!(matches!(
        kernel_stop,
        Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }
    ));
    // The source route takes the operands as arguments, so the same ceiling
    // stops at their admission, naming the same limit and amount.
    let Stop::ValueLimit {
        bound,
        needed: Needed::Exact(needed),
        ..
    } = kernel_stop
    else {
        panic!("ordering stop must state an exact amount: {kernel_stop:?}");
    };
    let Err(filament_eval::CallFailure::Supplied(supplied)) = qsl_binary_call(
        "<",
        qsl_type,
        qsl_type,
        "Boolean",
        left,
        right,
        short_limits,
    ) else {
        panic!("ordering FSL must stop at arithmetic");
    };
    let SuppliedCause::Limit(limit) = &supplied.cause else {
        panic!("ordering FSL must stop on a limit: {supplied:?}");
    };
    assert_eq!(
        (limit.limit_kind, limit.limit, limit.next_charge),
        (
            SuppliedLimitKind::Value(LimitKind::IntegerBits),
            *bound,
            *needed
        )
    );
}

fn d20() {
    ordering(
        decimal(15, 1),
        decimal(2, 0),
        "Decimal[0,100;0,1;exact]",
        limits(6, 2, 1, 2, 3, 1),
        3,
        6,
        4,
    );
}

fn d21() {
    ordering(
        decimal(100, 2),
        decimal(2, 0),
        "Decimal[0,100;0,2;exact]",
        limits(9, 3, 2, 2, 3, 1),
        6,
        9,
        7,
    );
}

fn d22() {
    let one = decimal(1, 0);
    let ty = target(0, 1, 0, 1000, RoundingMode::Exact);
    let base = limits(3323, 1001, 1000, 2, 4, 1);
    let outcome = rt(DecimalOperation::Multiply(&one, &one), &ty, base);
    let Outcome::Completed(value) = outcome else {
        panic!("D22 should complete: {outcome:?}");
    };
    assert_eq!(value.value().representation().scale(), 1000);
    assert_eq!(value.value().normalized(), one.normalized());
    assert!(value.loss().is_none());
    agreement(
        "*",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        copy_decimal(&one),
        copy_decimal(&one),
        &ty,
        base,
    );
    // The retained coefficient 10^1000 is 3322 bits.
    assert!(matches!(
        rt(
            DecimalOperation::Multiply(&one, &one),
            &ty,
            ValueLimits {
                integer_bits: 3321,
                ..base
            }
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        })
    ));
    agreement(
        "*",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        copy_decimal(&one),
        copy_decimal(&one),
        &ty,
        ValueLimits {
            integer_bits: 3321,
            ..base
        },
    );
    assert!(matches!(
        rt(
            DecimalOperation::Multiply(&one, &one),
            &ty,
            ValueLimits {
                scale_expansion: 999,
                ..base
            }
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::ScaleExpansion,
            ..
        })
    ));
    agreement(
        "*",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        copy_decimal(&one),
        one,
        &ty,
        ValueLimits {
            scale_expansion: 999,
            ..base
        },
    );
}

fn d23() {
    let one = decimal(1, 0);
    let ty = target(0, 1, 0, u64::from(u32::MAX), RoundingMode::Exact);
    let base = limits(u64::MAX, 64, u64::from(u32::MAX), 2, 4, 1);
    assert!(matches!(
        rt(DecimalOperation::Multiply(&one, &one), &ty, base),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::DecimalDigits,
            ..
        })
    ));
    agreement(
        "*",
        "Decimal[0,1;0,4294967295;exact]",
        "Decimal[0,1;0,4294967295;exact]",
        "Decimal[0,1;0,4294967295;exact]",
        copy_decimal(&one),
        one,
        &ty,
        base,
    );
}

fn d24() {
    let two = decimal(2, 0);
    let three = decimal(3, 0);
    let rounded = target(0, 100, 2, 2, RoundingMode::NearestEven);
    let base = limits(9, 3, 2, 2, 5, 1);
    let outcome = rt(DecimalOperation::Divide(&two, &three), &rounded, base);
    let Outcome::Completed(result) = outcome else {
        panic!("D24 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(67, 2).representation()
    );
    let loss = result.loss().expect("D24 rounds");
    assert_eq!(loss.exact_numerator(), &Integer::from(2_i64));
    assert_eq!(exact_denominator(loss), Integer::from(3_i64));
    assert_eq!(loss.rounded_coefficient(), &Integer::from(67_i64));
    assert_eq!(loss.rounded_scale(), 2);
    assert_eq!(loss.mode(), RoundingMode::NearestEven);
    assert!(matches!(
        rt(
            DecimalOperation::Divide(&two, &three),
            &rounded,
            ValueLimits {
                scale_expansion: 1,
                ..base
            }
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::ScaleExpansion,
            ..
        })
    ));

    let exact = target(0, 100, 2, 2, RoundingMode::Exact);
    let outcome = rt(DecimalOperation::Divide(&two, &three), &exact, base);
    assert!(matches!(
        outcome,
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::InexactDecimal { .. }
        )))
    ));

    let rational_owner = support::request_owner::RequestOwner::new();
    let rational = Rational::from_parts(
        &Integer::from(2_i64),
        &Integer::from(3_i64),
        &rational_owner.bounds,
        &rational_owner.workspace,
    )
    .expect("2/3 has a nonzero denominator");
    for (result_type, target, run_limits) in [
        ("Decimal[0,100;2,2;nearest-even]", &rounded, base),
        (
            "Decimal[0,100;2,2;nearest-even]",
            &rounded,
            ValueLimits {
                scale_expansion: 1,
                ..base
            },
        ),
        ("Decimal[0,100;2,2;exact]", &exact, base),
    ] {
        let kernel = rt(DecimalOperation::Divide(&two, &three), target, run_limits);
        let (qsl, losses) = qsl_convert(
            "Rational[0,2;1,3]",
            result_type,
            Value::Rational(copy_rational(&rational)),
            run_limits,
        );
        assert_decimal_agreement(kernel, qsl, &losses);
    }
}

const D25_WIDE_R: &str = "Decimal[0,1000;1,1;exact]";

fn d25_source(body: &str, result: &str, r_type: &str) -> Result<(), Vec<SemanticCheckRefusal>> {
    let text = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         type P = Decimal[0,1000;2,2;exact];\n\
         type R = {r_type};\n\
         function f using v(p: P, r: R): {result} pure {{ {body} }}\n"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir669-d25"),
        "decimal.native",
        text.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses D25 source");
    assert!(
        parsed.is_admissible(),
        "D25 syntax: {:?}",
        parsed.diagnostics()
    );
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds D25 source");
    let owner = support::request_owner::RequestOwner::new();
    PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("S3 assembles D25 source")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .map(|_| ())
}

fn d25() {
    let refusals = d25_source("p + convert<P>(r)", "P", D25_WIDE_R)
        .expect_err("S4 refuses an unproved conversion range");
    let [refusal] = refusals.as_slice() else {
        panic!("S4 must report one unproved-range refusal: {refusals:?}");
    };
    assert!(matches!(
        refusal.cause.as_ref(),
        CheckCause::Unproved(Obligation::Range { .. })
    ));
    assert_eq!(
        refusal
            .cause
            .catalog_code()
            .expect("catalog cause")
            .to_string(),
        "undefined_expression/unproved-range"
    );
    // `convert<P>(r)` is the second operand of the body's `+`.
    assert_eq!(
        refusal.location.origin,
        filament_semantic_value::location::ExpressionOwner::Body {
            function: "f".to_owned(),
            index: 0
        }
    );
    assert_eq!(
        (refusal.location.depth(), refusal.location.last_index()),
        (1, Some(1))
    );
    d25_source("p + convert<P>(r)", "P", "Decimal[0,100;1,1;exact]")
        .expect("S4 admits the conversion proved from the declared domain");
    let refusals =
        d25_source("p + r", "P", D25_WIDE_R).expect_err("S4 refuses mixed Decimal profiles");
    let [refusal] = refusals.as_slice() else {
        panic!("S4 must report one mixed-profile refusal: {refusals:?}");
    };
    assert!(matches!(
        refusal.cause.as_ref(),
        CheckCause::IllTyped(IllTypedCause::TypeMismatch)
    ));
    for (body, result_type) in [
        ("let v = decimal(15,1) + decimal(225,2) in v", "P"),
        ("decimal(15,1) = decimal(150,2)", "Boolean"),
    ] {
        let refusals = d25_source(body, result_type, D25_WIDE_R)
            .expect_err("S4 refuses literals with no unique Decimal type");
        let [refusal] = refusals.as_slice() else {
            panic!("D25 {body} must have one ambiguous-literal refusal: {refusals:?}");
        };
        assert!(matches!(
            refusal.cause.as_ref(),
            CheckCause::IllTyped(IllTypedCause::AmbiguousLiteral)
        ));
    }
    d25_source("p + decimal(15,1)", "P", D25_WIDE_R).expect("S4 types literal from P operand");
    d25_source("decimal(15,1) + decimal(225,2)", "P", D25_WIDE_R)
        .expect("S4 types literals from declared result");
}

fn d26() {
    let left = decimal(100, 2);
    let right = decimal(3, 0);
    // FR-418-AC-19: reading `(100,2)` expands 10^2, so its retained scale is
    // admitted against scale_expansion. Only checked values are charged to
    // integer_bits, so the seven bits of 100 are the widest.
    let base = limits(9, 4, 2, 2, 4, 1);
    for (result_type, mode) in [
        ("Decimal[-9,9;0,0;toward-zero]", RoundingMode::TowardZero),
        ("Decimal[-9,9;0,0;exact]", RoundingMode::Exact),
    ] {
        let ty = target(-9, 9, 0, 0, mode);
        let outcome = rt(DecimalOperation::Multiply(&left, &right), &ty, base);
        decimal_result(outcome, 3, 0, false);
        assert!(matches!(
            rt(
                DecimalOperation::Multiply(&left, &right),
                &ty,
                ValueLimits {
                    integer_bits: 6,
                    ..base
                }
            ),
            Outcome::Stopped(Stop::ValueLimit {
                limit: LimitKind::IntegerBits,
                ..
            })
        ));
        let (qsl, losses) = qsl_decimal_literal("decimal(100,2) * decimal(3,0)", result_type, base)
            .expect("S4 admits D26 Decimal literals");
        let kernel = rt(DecimalOperation::Multiply(&left, &right), &ty, base);
        assert_decimal_agreement(kernel, qsl, &losses);
        for limited in [
            ValueLimits { ..base },
            ValueLimits {
                integer_bits: 6,
                ..base
            },
        ] {
            let (qsl, losses) =
                qsl_decimal_literal("decimal(100,2) * decimal(3,0)", result_type, limited)
                    .expect("S4 admits D26 Decimal literals with a limited meter");
            let kernel = rt(DecimalOperation::Multiply(&left, &right), &ty, limited);
            assert_decimal_agreement(kernel, qsl, &losses);
        }
    }
}

fn d27() {
    let left = decimal(1200, 3);
    let right = decimal(7, 0);
    let ty = target(-1000, 1000, 0, 1, RoundingMode::NearestEven);
    let base = limits(11, 4, 2, 2, 5, 1);
    let outcome = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    let Outcome::Completed(result) = outcome else {
        panic!("D27 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(2, 1).representation()
    );
    let loss = result.loss().expect("D27 rounds");
    assert_eq!(loss.exact_numerator(), &Integer::from(6_i64));
    assert_eq!(exact_denominator(loss), Integer::from(35_i64));
    assert_eq!(loss.rounded_coefficient(), &Integer::from(2_i64));
    assert_eq!(loss.rounded_scale(), 1);
    assert_eq!(loss.mode(), RoundingMode::NearestEven);
    assert!(matches!(
        rt(
            DecimalOperation::Divide(&left, &right),
            &ty,
            ValueLimits {
                scale_expansion: 1,
                ..base
            }
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::ScaleExpansion,
            ..
        })
    ));
    let (qsl, losses) = qsl_decimal_literal(
        "decimal(1200,3) / decimal(7,0)",
        "Decimal[-1000,1000;0,1;nearest-even]",
        base,
    )
    .expect("S4 admits D27 Decimal literals");
    let kernel = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    assert_decimal_agreement(kernel, qsl, &losses);
    let limited = ValueLimits {
        scale_expansion: 1,
        ..base
    };
    let (qsl, losses) = qsl_decimal_literal(
        "decimal(1200,3) / decimal(7,0)",
        "Decimal[-1000,1000;0,1;nearest-even]",
        limited,
    )
    .expect("S4 admits D27 Decimal literals with a limited meter");
    let kernel = rt(DecimalOperation::Divide(&left, &right), &ty, limited);
    assert_decimal_agreement(kernel, qsl, &losses);
}

fn d28() {
    for (body, result_type) in [
        (
            "decimal(150,2) * decimal(2,0)",
            "Decimal[-9,9;0,0;toward-zero]",
        ),
        (
            "decimal(1234,3) / decimal(2,0)",
            "Decimal[-1000,1000;0,1;nearest-even]",
        ),
    ] {
        let refusals = qsl_decimal_literal(body, result_type, UNLIMITED)
            .expect_err("S4 refuses a literal outside the declared Decimal type");
        let [refusal] = refusals.as_slice() else {
            panic!("D28 {body} must have one type-mismatch refusal: {refusals:?}");
        };
        assert!(matches!(
            refusal.cause.as_ref(),
            CheckCause::IllTyped(IllTypedCause::TypeMismatch)
        ));
    }
    let (outcome, _) = qsl_decimal_literal(
        "decimal(100,2) * decimal(3,0)",
        "Decimal[-9,9;0,0;toward-zero]",
        UNLIMITED,
    )
    .expect("S4 admits the D26 source form");
    assert!(matches!(outcome, Outcome::Completed(Value::Decimal(_))));
}

fn d03_exact_fsl_agreement() {
    let ty = target(-9, 9, 0, 0, RoundingMode::Exact);
    for value in [decimal(25, 1), decimal(-25, 1)] {
        conversion_agreement(
            value,
            "Decimal[-25,25;1,1;exact]",
            "Decimal[-9,9;0,0;exact]",
            &ty,
        );
    }
}

fn d29() {
    const HEADER: &str = "language \"ix:native\" edition \"1-draft\";\n\
        profile v = \"filament.value.complete/v1\";\n";
    let cases = [
        (
            "Decimal[0,10;0,0]",
            "Decimal[0,10;0,0;exact]",
            "type P = Decimal[0,10;0,0];\nfunction f using v(p: P): P pure { p }\n",
            0,
            10,
            0,
            5,
        ),
        (
            "Decimal[0,100;2,2]",
            "Decimal[0,100;2,2;exact]",
            "function f using v(q: Rational[0,2;1,3]): Decimal[0,100;2,2;exact] pure { convert<Decimal[0,100;2,2]>(q) }\n",
            0,
            100,
            2,
            50,
        ),
        (
            "Decimal[-100,100;2,2]",
            "Decimal[-100,100;2,2;exact]",
            "dimension Length;\nunit m : Length = rational(1, 1);\ntype P = Quantity<m, Decimal[-100,100;2,2]>;\nfunction f using v(q: P): P pure { q }\n",
            -100,
            100,
            2,
            75,
        ),
    ];
    for (index, (missing_mode, explicit_mode, body, lower, upper, scale, coefficient)) in
        cases.into_iter().enumerate()
    {
        let source = format!("{HEADER}{body}");
        let parsed = fsl_cst::parse(
            &fsl_cst::ParserContext::new(),
            fsl_foundation::SourceIdentity::new("agent-ix", "ir1344-d29"),
            "decimal.native",
            source.as_bytes(),
            fsl_cst::SyntaxLimits::default(),
        )
        .expect("S1 reads the original D29 source");
        assert!(
            !parsed.is_admissible(),
            "D29 case {index} must refuse missing rounding at S1"
        );
        assert!(!parsed.diagnostics().is_empty());
        for diagnostic in parsed.diagnostics() {
            assert_eq!(diagnostic.phase, fsl_foundation::Phase::Parse);
            assert_eq!(diagnostic.code, fsl_foundation::Code::InvalidSyntax);
        }
        // Refused syntax never enters forms, type checking or evaluation.
        assert_eq!(source.matches(missing_mode).count(), 1);
        let exact_source = source.replace(missing_mode, explicit_mode);
        let exact_parsed = fsl_cst::parse(
            &fsl_cst::ParserContext::new(),
            fsl_foundation::SourceIdentity::new("agent-ix", "ir1344-d29"),
            "decimal.native",
            exact_source.as_bytes(),
            fsl_cst::SyntaxLimits::default(),
        )
        .expect("S1 reads the explicit exact counterpart");
        assert!(
            exact_parsed.is_admissible(),
            "D29 exact case {index}: {:?}",
            exact_parsed.diagnostics()
        );
        let unit =
            fsl_forms::build_unit(&exact_parsed).expect("S2 builds the explicit exact source");
        let owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
        let source_owner = support::request_owner::RequestOwner::with_limits(UNLIMITED);
        let graph = PackageDeclarations::assemble(
            exact_parsed.source().reference().clone(),
            "ir-1344".to_owned(),
            unit,
            SelectedModels::default(),
            Vec::new(),
            &source_owner.bounds,
            &source_owner.workspace,
        )
        .expect("S3 assembles the explicit exact source")
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("S4 admits the explicit exact counterpart");

        // RT has an explicit rounding carrier, not a source-parser default.
        // The quantity case checks only its Decimal carrier here; its real
        // unit m was admitted above, and no RT quantity identity is invented.
        let ty = target(lower, upper, scale, scale, RoundingMode::Exact);
        assert_eq!(ty.rounding(), RoundingMode::Exact);
        let witness = decimal(coefficient, u32::try_from(scale).unwrap());
        decimal_result(
            rt(DecimalOperation::Round(&witness), &ty, UNLIMITED),
            coefficient,
            u32::try_from(scale).unwrap(),
            false,
        );

        if index == 1 {
            let package = CheckedPackage::link(graph);
            let input = Rational::from_parts(
                &Integer::from(1_i64),
                &Integer::from(2_i64),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("half witness admits");
            let mut context = owner.eval_context();
            let evaluated = package
                .call(
                    &QualifiedName::unqualified("f", &source_owner.bounds, &source_owner.workspace)
                        .unwrap(),
                    vec![Value::Rational(input)],
                    &ObjectEnvironment::default(),
                    &mut context,
                )
                .expect("the exact D29 conversion accepts its exact half witness");
            let FamilyOutcome::Evaluated(qsl) = evaluated.outcome else {
                panic!("D29 exact conversion must reach the native kernel");
            };
            let losses = evaluated
                .losses
                .into_iter()
                .map(|loss| loss.loss)
                .collect::<Vec<_>>();
            let one = decimal(1, 0);
            let two = decimal(2, 0);
            let kernel = rt(DecimalOperation::Divide(&one, &two), &ty, UNLIMITED);
            assert!(
                matches!(&kernel, Outcome::Completed(result) if result.value().representation() == decimal(50, 2).representation() && result.loss().is_none())
            );
            assert_decimal_agreement(kernel, qsl, &losses);
        }
    }
}

#[test]
#[ignore = "QSL-1393: S4 CheckCause::Unproved(Nonzero) for a zero divisor"]
fn d06_fsl_probe() {
    let ty = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    agreement(
        "/",
        "Decimal[-1000,1000;0,2;nearest-even]",
        "Decimal[-1000,1000;0,2;nearest-even]",
        "Decimal[-1000,1000;0,2;nearest-even]",
        decimal(1, 0),
        decimal(0, 3),
        &ty,
        UNLIMITED,
    );
}

fn d07_fsl_agreement() {
    let ty = target(-2, 2, 0, 0, RoundingMode::NearestAway);
    conversion_agreement(
        decimal(25, 1),
        "Decimal[25,25;1,1;exact]",
        "Decimal[-2,2;0,0;nearest-away]",
        &ty,
    );
}

fn d08_fsl_agreement() {
    let ty = target(-2, 2, 0, 0, RoundingMode::Exact);
    for coefficient in [-2, 2, -3, 3] {
        conversion_agreement(
            decimal(coefficient, 0),
            "Decimal[-3,3;0,0;exact]",
            "Decimal[-2,2;0,0;exact]",
            &ty,
        );
    }
}

#[test]
#[ignore = "QSL-1393: S4 CheckCause::Unproved(Nonzero) for a zero divisor"]
fn d15_fsl_probe() {
    let ty = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    agreement(
        "/",
        "Decimal[-1000,1000;0,2;nearest-even]",
        "Decimal[-1000,1000;0,2;nearest-even]",
        "Decimal[-1000,1000;0,2;nearest-even]",
        decimal(1, 0),
        decimal(0, 3),
        &ty,
        limits(8, 3, 2, 2, 1, 1),
    );
}

fn d16_fsl_agreement() {
    let ty = target(-2, 2, 0, 0, RoundingMode::NearestAway);
    let base = limits(5, 2, 1, 1, 4, 0);
    for limit in [base, ValueLimits { ..base }] {
        conversion_agreement_limited(
            decimal(25, 1),
            "Decimal[25,25;1,1;exact]",
            "Decimal[-2,2;0,0;nearest-away]",
            &ty,
            limit,
        );
    }
}
