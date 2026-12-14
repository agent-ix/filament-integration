// SPDX-License-Identifier: AGPL-3.0-or-later
//! TC-185 decimal qualification, composed through FSL and the exact kernel.
//!
//! FSpec owns the vector identities. The assertions below execute each
//! vector; they do not derive expected behavior by parsing its prose.

use filament_eval::{CallFailure, FamilyOutcome};
use filament_exact::{
    evaluate_decimal, order_numbers, planned_equality, ChargePoint, Decimal, DecimalOperation,
    DecimalResult, DecimalType, IllTypedCause, Integer, LimitKind, Meter, OrderedOperands,
    OrderingOperator, Outcome, Rational, Refusal, RoundingMode, ScalarLimits, Undefined, Value,
};
use filament_semantic_value::{call::InputRefusal, checking::CheckingLimits, loss::ValueLoss};
use filament_specification::{vectors_of, TestCase};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::{CheckCause, Obligation, PackageDeclarations, SemanticCheckRefusal},
    model::{intake::SelectedModels, object_environment::ObjectEnvironment},
};
use ix_trace_rs::trace;

const UNLIMITED: ScalarLimits = ScalarLimits {
    integer_bits: u64::MAX,
    decimal_digits: u64::MAX,
    scale_expansion: u64::MAX,
    text_input_bytes: u64::MAX,
    text_scalars: u64::MAX,
    normalized_scalars: u64::MAX,
    unit_edges: u64::MAX,
    value_occurrences: u64::MAX,
    work_units: u64::MAX,
    result_units: u64::MAX,
    projection_bytes: u64::MAX,
};

fn decimal(coefficient: i64, scale: u32) -> Decimal {
    Decimal::new(Integer::from(coefficient), scale)
}

fn target(lower: i64, upper: i64, first: u64, last: u64, mode: RoundingMode) -> DecimalType {
    DecimalType::new(
        Integer::from(lower),
        Integer::from(upper),
        first,
        last,
        mode,
    )
    .expect("the target is well formed")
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

fn denied<T: std::fmt::Debug>(
    outcome: Outcome<T>,
    kind: LimitKind,
    point: ChargePoint,
    consumed: u64,
    next: u64,
) {
    let Outcome::Incomplete(record) = outcome else {
        panic!("expected an incomplete outcome, got {outcome:?}");
    };
    assert_eq!(record.limit_kind, kind);
    assert_eq!(record.charge_point, point);
    assert_eq!(record.consumed, consumed);
    assert_eq!(record.next_charge, Integer::from(next));
}

fn rt(
    operation: DecimalOperation<'_>,
    ty: &DecimalType,
    limits: ScalarLimits,
) -> (Outcome<DecimalResult>, Meter) {
    let mut meter = Meter::new(limits);
    let outcome = evaluate_decimal(operation, ty, &mut meter);
    (outcome, meter)
}

/// A direct FSL function call. Parameters keep operand construction outside
/// the measured operation; FSL charges one extra `function.call` work unit.
fn qsl_binary(
    operator: &str,
    left_type: &str,
    right_type: &str,
    result_type: &str,
    left: Decimal,
    right: Decimal,
    limits: ScalarLimits,
) -> (Outcome<Value>, Vec<ValueLoss>, Meter) {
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
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("S3 assembles the decimal function")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("S4 checks the decimal function");
    let package = CheckedPackage::link(graph);
    let mut meter = Meter::new(limits);
    let evaluation = package
        .call(
            &QualifiedName::unqualified("f").expect("f is an identifier"),
            vec![Value::Decimal(left), Value::Decimal(right)],
            &ObjectEnvironment::default(),
            &mut meter,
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
    (outcome, losses, meter)
}

fn qsl_convert(
    input_type: &str,
    result_type: &str,
    input: Value,
    limits: ScalarLimits,
) -> (Outcome<Value>, Vec<ValueLoss>, Meter) {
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
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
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
    let mut meter = Meter::new(limits);
    let evaluation = package
        .call(
            &QualifiedName::unqualified("f").expect("f is an identifier"),
            vec![input],
            &ObjectEnvironment::default(),
            &mut meter,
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
    (outcome, losses, meter)
}

fn qsl_decimal_literal(
    body: &str,
    result_type: &str,
    limits: ScalarLimits,
) -> Result<(Outcome<Value>, Vec<ValueLoss>, Meter), Vec<SemanticCheckRefusal>> {
    qsl_decimal_literal_with_denial(body, result_type, limits, None)
}

fn qsl_decimal_literal_with_denial(
    body: &str,
    result_type: &str,
    limits: ScalarLimits,
    denial: Option<filament_exact::InjectedDenial>,
) -> Result<(Outcome<Value>, Vec<ValueLoss>, Meter), Vec<SemanticCheckRefusal>> {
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
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("S3 assembles Decimal literal source")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )?;
    let package = CheckedPackage::link(graph);
    let mut meter = match denial {
        Some(denial) => Meter::new(limits).with_injected_denial(denial),
        None => Meter::new(limits),
    };
    let evaluation = package
        .call(
            &QualifiedName::unqualified("f").expect("f is an identifier"),
            Vec::new(),
            &ObjectEnvironment::default(),
            &mut meter,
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
    Ok((outcome, losses, meter))
}

fn literal_division_agreement(
    body: &str,
    result_type: &str,
    left: &Decimal,
    right: &Decimal,
    target: &DecimalType,
    limits: ScalarLimits,
) {
    let (kernel, kernel_meter) = rt(DecimalOperation::Divide(left, right), target, limits);
    let (qsl, losses, qsl_meter) = qsl_decimal_literal(
        body,
        result_type,
        ScalarLimits {
            work_units: limits.work_units.saturating_add(1),
            ..limits
        },
    )
    .expect("S4 admits same-type nonzero Decimal literal division");
    if !matches!(qsl, Outcome::Completed(_)) {
        assert!(losses.is_empty(), "noncompleted division retains no loss");
    }
    assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
}

fn conversion_agreement(input: Decimal, input_type: &str, result_type: &str, target: &DecimalType) {
    conversion_agreement_limited(input, input_type, result_type, target, UNLIMITED);
}

fn assert_scalar_meter_agreement(qsl: &Meter, kernel: &Meter) {
    let Some(call) = qsl.admitted_charges().first() else {
        panic!("checked FSL call must charge function.call before scalar evaluation");
    };
    assert_eq!(call.point, ChargePoint::FunctionCall);
    assert_eq!(
        &qsl.admitted_charges()[1..],
        kernel.admitted_charges(),
        "ordered scalar charge point and amount sequence"
    );
    for kind in LimitKind::ALL {
        let offset = u64::from(kind == LimitKind::WorkUnits);
        assert_eq!(
            qsl.consumed(kind),
            kernel.consumed(kind) + offset,
            "{}",
            kind.as_str()
        );
    }
}

fn conversion_agreement_limited(
    input: Decimal,
    input_type: &str,
    result_type: &str,
    target: &DecimalType,
    limits: ScalarLimits,
) {
    let (kernel, kernel_meter) = rt(DecimalOperation::Round(&input), target, limits);
    let qsl_limits = ScalarLimits {
        work_units: limits.work_units.saturating_add(1),
        ..limits
    };
    let (qsl, losses, qsl_meter) =
        qsl_convert(input_type, result_type, Value::Decimal(input), qsl_limits);
    assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
}

fn agreement(
    operator: &str,
    left_type: &str,
    right_type: &str,
    result_type: &str,
    left: Decimal,
    right: Decimal,
    target: &DecimalType,
    limits: ScalarLimits,
) {
    let operation = match operator {
        "+" => DecimalOperation::Add(&left, &right),
        "*" => DecimalOperation::Multiply(&left, &right),
        "/" => DecimalOperation::Divide(&left, &right),
        other => panic!("unsupported decimal operation {other}"),
    };
    let (kernel, kernel_meter) = rt(operation, target, limits);
    let mut qsl_limits = limits;
    qsl_limits.work_units = qsl_limits.work_units.saturating_add(1);
    let (qsl, losses, qsl_meter) = qsl_binary(
        operator,
        left_type,
        right_type,
        result_type,
        left,
        right,
        qsl_limits,
    );
    assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
}

fn assert_decimal_agreement(
    kernel: Outcome<DecimalResult>,
    kernel_meter: &Meter,
    qsl: Outcome<Value>,
    losses: &[ValueLoss],
    qsl_meter: &Meter,
) {
    match (kernel, qsl) {
        (Outcome::Completed(expected), Outcome::Completed(Value::Decimal(actual))) => {
            assert_eq!(actual.representation(), expected.value().representation());
            match expected.loss() {
                Some(loss) => assert_eq!(losses, [ValueLoss::Decimal(loss.clone())]),
                None => assert!(losses.is_empty()),
            }
        }
        (Outcome::Undefined(expected), Outcome::Undefined(actual)) => assert_eq!(actual, expected),
        (Outcome::Refused(expected), Outcome::Refused(actual)) => assert_eq!(actual, expected),
        (Outcome::Incomplete(expected), Outcome::Incomplete(actual)) => {
            assert_eq!(actual.limit_kind, expected.limit_kind);
            assert_eq!(actual.charge_point, expected.charge_point);
            assert_eq!(actual.next_charge, expected.next_charge);
            let offset = u64::from(expected.limit_kind == LimitKind::WorkUnits);
            assert_eq!(actual.limit, expected.limit + offset);
            assert_eq!(actual.consumed, expected.consumed + offset);
        }
        (expected, actual) => {
            panic!("FSL/RT decimal disagreement: RT {expected:?}, FSL {actual:?}")
        }
    }
    assert_scalar_meter_agreement(qsl_meter, kernel_meter);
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
    work: u64,
    results: u64,
) -> ScalarLimits {
    ScalarLimits {
        integer_bits: bits,
        decimal_digits: digits,
        scale_expansion: scale,
        text_input_bytes: 0,
        text_scalars: 0,
        normalized_scalars: 0,
        unit_edges: 0,
        value_occurrences: occurrences,
        work_units: work,
        result_units: results,
        projection_bytes: 0,
    }
}

fn d01() {
    let left = decimal(10, 1);
    let right = decimal(100, 2);
    assert_eq!(left.normalized(), decimal(1, 0).representation());
    assert_eq!(right.normalized(), left.normalized());
    assert_ne!(left.representation(), right.representation());
    let mut kernel_meter = Meter::new(UNLIMITED);
    assert_eq!(
        planned_equality(
            &Value::Decimal(left.clone()),
            &Value::Decimal(right.clone()),
            &mut kernel_meter,
        ),
        Outcome::Completed(true)
    );
    let (outcome, losses, qsl_meter) = qsl_binary(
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
    assert_scalar_meter_agreement(&qsl_meter, &kernel_meter);
}

fn d02() {
    let left = decimal(125, 2);
    let right = decimal(75, 2);
    let ty = target(0, 1000, 0, 2, RoundingMode::Exact);
    let (outcome, _) = rt(DecimalOperation::Add(&left, &right), &ty, UNLIMITED);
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
            let (outcome, meter) = rt(DecimalOperation::Round(&operand), &ty, UNLIMITED);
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
            assert_eq!(loss.exact_denominator(), Integer::from(2_i64));
            assert_eq!(loss.rounded_coefficient(), &Integer::from(coefficient));
            assert_eq!(loss.rounded_scale(), 0);
            assert_eq!(loss.mode(), mode);
            assert_eq!(meter.consumed(LimitKind::WorkUnits), 5);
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
            rt(DecimalOperation::Round(&operand), &ty, UNLIMITED).0,
            Outcome::Refused(Refusal::InexactDecimal { .. })
        ));
    }
    d03_exact_fsl_agreement();
}

fn d04() {
    let left = decimal(1, 0);
    let right = decimal(8, 0);
    let ty = target(0, 1000, 3, 3, RoundingMode::Exact);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &ty, UNLIMITED).0,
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
        rt(DecimalOperation::Divide(&left, &right), &exact, UNLIMITED).0,
        Outcome::Refused(Refusal::InexactDecimal { .. })
    ));
    let rounded = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    let (outcome, _) = rt(DecimalOperation::Divide(&left, &right), &rounded, UNLIMITED);
    let Outcome::Completed(result) = outcome else {
        panic!("third rounds: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(33, 2).representation()
    );
    let loss = result.loss().expect("third records loss");
    assert_eq!(loss.exact_numerator(), &Integer::from(1_i64));
    assert_eq!(loss.exact_denominator(), Integer::from(3_i64));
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
        rt(DecimalOperation::Divide(&left, &right), &ty, UNLIMITED).0,
        Outcome::Undefined(Undefined::DivisionByZero)
    );
}

fn d07() {
    let operand = decimal(25, 1);
    let ty = target(-2, 2, 0, 0, RoundingMode::NearestAway);
    let (outcome, meter) = rt(DecimalOperation::Round(&operand), &ty, UNLIMITED);
    assert!(matches!(
        outcome,
        Outcome::Refused(Refusal::DecimalOutOfDomain { .. })
    ));
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 4);
    assert_eq!(meter.consumed(LimitKind::ResultUnits), 0);
    d07_fsl_agreement();
}

fn d08() {
    let ty = target(-2, 2, 0, 0, RoundingMode::Exact);
    for coefficient in [-2, 2] {
        let value = decimal(coefficient, 0);
        decimal_result(
            rt(DecimalOperation::Round(&value), &ty, UNLIMITED).0,
            coefficient,
            0,
            false,
        );
    }
    for coefficient in [-3, 3] {
        let value = decimal(coefficient, 0);
        assert!(matches!(
            rt(DecimalOperation::Round(&value), &ty, UNLIMITED).0,
            Outcome::Refused(Refusal::DecimalOutOfDomain { .. })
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
        rt(DecimalOperation::Divide(&left, &right), &ty, exact_limits).0,
        33,
        2,
        true,
    );

    let mut meter = Meter::new(exact_limits).with_injected_denial(filament_exact::InjectedDenial {
        point: ChargePoint::DecimalResultRetain,
        occurrence: std::num::NonZeroU64::new(1).unwrap(),
    });
    let denied_outcome = evaluate_decimal(DecimalOperation::Divide(&left, &right), &ty, &mut meter);
    denied(
        denied_outcome,
        LimitKind::WorkUnits,
        ChargePoint::DecimalResultRetain,
        4,
        1,
    );
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 4);
    literal_division_agreement(
        "decimal(1,0) / decimal(3,0)",
        "Decimal[-1000,1000;0,2;nearest-even]",
        &left,
        &right,
        &ty,
        exact_limits,
    );
    let injection = filament_exact::InjectedDenial {
        point: ChargePoint::DecimalResultRetain,
        occurrence: std::num::NonZeroU64::new(1).unwrap(),
    };
    let mut kernel_meter = Meter::new(exact_limits).with_injected_denial(injection);
    let kernel = evaluate_decimal(
        DecimalOperation::Divide(&left, &right),
        &ty,
        &mut kernel_meter,
    );
    let (qsl, losses, qsl_meter) = qsl_decimal_literal_with_denial(
        "decimal(1,0) / decimal(3,0)",
        "Decimal[-1000,1000;0,2;nearest-even]",
        ScalarLimits {
            work_units: exact_limits.work_units + 1,
            ..exact_limits
        },
        Some(injection),
    )
    .expect("S4 admits D09 literal division with result-retain denial");
    assert!(
        losses.is_empty(),
        "denied D09 retains no rounded result loss"
    );
    assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
}

fn d10() {
    for (lo, hi, first, last) in [(3_i64, 2_i64, 0, 0), (0, 9, 2, 1), (0, 9, 0, 4_294_967_296)] {
        assert!(DecimalType::new(
            Integer::from(lo),
            Integer::from(hi),
            first,
            last,
            RoundingMode::Exact
        )
        .is_err());
        assert!(!qsl_type_admitted(lo, hi, first, last));
    }
    for (lo, hi, first, last) in [(2_i64, 2_i64, 1, 1), (0, 9, 0, 4_294_967_295)] {
        assert!(DecimalType::new(
            Integer::from(lo),
            Integer::from(hi),
            first,
            last,
            RoundingMode::Exact
        )
        .is_ok());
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
    let declarations = match PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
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

fn qsl_membership_limited(type_spelling: &str, value: Decimal, limits: ScalarLimits) -> bool {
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
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("S3 assembles membership function")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("S4 checks membership function");
    let package = CheckedPackage::link(graph);
    let mut meter = Meter::new(limits);
    match package.call(
        &QualifiedName::unqualified("f").expect("f is an identifier"),
        vec![Value::Decimal(value.clone())],
        &ObjectEnvironment::default(),
        &mut meter,
    ) {
        Ok(evaluation) => {
            if let FamilyOutcome::Evaluated(Outcome::Incomplete(refusal)) = &evaluation.outcome {
                assert_eq!(limits.work_units, 0);
                assert_eq!(refusal.limit_kind, LimitKind::WorkUnits);
                assert_eq!(refusal.charge_point, ChargePoint::FunctionCall);
                assert_eq!(refusal.limit, 0);
                assert_eq!(refusal.consumed, 0);
                assert_eq!(refusal.next_charge, Integer::from(1_i64));
                assert_eq!(meter.admission_count(), 0);
                return true;
            }
            let FamilyOutcome::Evaluated(Outcome::Completed(Value::Decimal(actual))) =
                evaluation.outcome
            else {
                panic!("member did not retain a decimal: {:?}", evaluation.outcome);
            };
            assert_eq!(actual.representation(), value.representation());
            assert_eq!(meter.consumed(LimitKind::WorkUnits), 1);
            true
        }
        Err(CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 })) => {
            assert_eq!(meter.admission_count(), 0);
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
        assert!(wide.contains(&value));
        assert!(qsl_membership("Decimal[0,10000;2,2;exact]", value));
    }
    let narrow = target(0, 9999, 2, 2, RoundingMode::Exact);
    assert!(!narrow.contains(&decimal(100, 0)));
    assert!(narrow.contains(&decimal(9999, 2)));
    assert!(!qsl_membership(
        "Decimal[0,9999;2,2;exact]",
        decimal(100, 0)
    ));
    assert!(qsl_membership(
        "Decimal[0,9999;2,2;exact]",
        decimal(9999, 2)
    ));
    assert!(!target(-9, 9, 0, 2, RoundingMode::Exact).contains(&decimal(1, 3)));
    assert!(!qsl_membership("Decimal[-9,9;0,2;exact]", decimal(1, 3)));
    assert_eq!(
        wide.contains(&decimal(1, 0)),
        wide.contains(&decimal(1000, 3))
    );
}

fn d12_rt_only() {
    let left = decimal(1, 0);
    let right = decimal(3, 0);
    let wide = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &wide, UNLIMITED).0,
        33,
        2,
        true,
    );

    let narrow = target(-10, 10, 0, 2, RoundingMode::NearestEven);
    assert!(matches!(
        rt(DecimalOperation::Divide(&left, &right), &narrow, UNLIMITED).0,
        Outcome::Refused(Refusal::DecimalOutOfDomain { .. })
    ));
}

fn d13_rt_only() {
    let left = decimal(150, 2);
    let right = decimal(2, 0);
    for mode in [RoundingMode::TowardZero, RoundingMode::Exact] {
        let ty = target(-9, 9, 0, 0, mode);
        let base = limits(10, 4, 0, 2, 4, 1);
        decimal_result(
            rt(DecimalOperation::Multiply(&left, &right), &ty, base).0,
            3,
            0,
            false,
        );

        let short_work = ScalarLimits {
            work_units: 3,
            ..base
        };
        denied(
            rt(DecimalOperation::Multiply(&left, &right), &ty, short_work).0,
            LimitKind::WorkUnits,
            ChargePoint::DecimalResultRetain,
            3,
            1,
        );

        let short_bits = ScalarLimits {
            integer_bits: 9,
            ..base
        };
        denied(
            rt(DecimalOperation::Multiply(&left, &right), &ty, short_bits).0,
            LimitKind::IntegerBits,
            ChargePoint::DecimalArithmetic,
            8,
            10,
        );
    }
}

fn d14() {
    let left = decimal(1, 0);
    let right = decimal(3, 0);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::Exact);
    let base = limits(8, 3, 2, 2, 3, 1);
    let (outcome, meter) = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    assert!(matches!(
        outcome,
        Outcome::Refused(Refusal::InexactDecimal { .. })
    ));
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 3);

    denied(
        rt(
            DecimalOperation::Divide(&left, &right),
            &ty,
            ScalarLimits {
                work_units: 2,
                ..base
            },
        )
        .0,
        LimitKind::WorkUnits,
        ChargePoint::DecimalArithmetic,
        2,
        1,
    );
    for limited in [
        base,
        ScalarLimits {
            work_units: 2,
            ..base
        },
    ] {
        literal_division_agreement(
            "decimal(1,0) / decimal(3,0)",
            "Decimal[-1000,1000;0,2;exact]",
            &left,
            &right,
            &ty,
            limited,
        );
    }
}

fn d15() {
    let left = decimal(1, 0);
    let zero = decimal(0, 3);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::NearestEven);
    let base = limits(8, 3, 2, 2, 1, 1);
    let (outcome, meter) = rt(DecimalOperation::Divide(&left, &zero), &ty, base);
    assert_eq!(outcome, Outcome::Undefined(Undefined::DivisionByZero));
    assert_eq!(meter.consumed(LimitKind::ScaleExpansion), 0);
    denied(
        rt(
            DecimalOperation::Divide(&left, &zero),
            &ty,
            ScalarLimits {
                work_units: 0,
                ..base
            },
        )
        .0,
        LimitKind::WorkUnits,
        ChargePoint::DecimalOperands,
        0,
        1,
    );
}

fn d16() {
    let value = decimal(25, 1);
    let ty = target(-2, 2, 0, 0, RoundingMode::NearestAway);
    let base = limits(5, 2, 0, 1, 4, 0);
    let (outcome, meter) = rt(DecimalOperation::Round(&value), &ty, base);
    assert!(matches!(
        outcome,
        Outcome::Refused(Refusal::DecimalOutOfDomain { .. })
    ));
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 4);
    assert_eq!(meter.consumed(LimitKind::ResultUnits), 0);
    denied(
        rt(
            DecimalOperation::Round(&value),
            &ty,
            ScalarLimits {
                work_units: 3,
                ..base
            },
        )
        .0,
        LimitKind::WorkUnits,
        ChargePoint::DecimalRounding,
        3,
        1,
    );
    d16_fsl_agreement();
}

fn d17() {
    let left = decimal(100, 2);
    let right = decimal(1, 0);
    let ty = target(-1000, 1000, 0, 2, RoundingMode::Exact);
    let base = limits(7, 3, 1, 2, 4, 1);
    decimal_result(
        rt(DecimalOperation::Divide(&left, &right), &ty, base).0,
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
    let (outcome, _) = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    let Outcome::Completed(result) = outcome else {
        panic!("D18 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(6, 1).representation()
    );
    let loss = result.loss().expect("D18 rounds");
    assert_eq!(loss.exact_numerator(), &Integer::from(617_i64));
    assert_eq!(loss.exact_denominator(), Integer::from(1000_i64));

    denied(
        rt(
            DecimalOperation::Divide(&left, &right),
            &ty,
            ScalarLimits {
                scale_expansion: 1,
                ..base
            },
        )
        .0,
        LimitKind::ScaleExpansion,
        ChargePoint::DecimalScaleExpansion,
        0,
        2,
    );
}

fn d19() {
    let ty = target(
        0,
        10,
        u64::from(u32::MAX),
        u64::from(u32::MAX),
        RoundingMode::Exact,
    );
    assert!(ty.contains(&decimal(0, 0)));
    assert!(!ty.contains(&decimal(1, 0)));
    let qsl_type = "Decimal[0,10;4294967295,4294967295;exact]";
    let zero = limits(0, 0, 0, 0, 0, 0);
    assert!(qsl_membership_limited(qsl_type, decimal(0, 0), zero));
    assert!(!qsl_membership_limited(qsl_type, decimal(1, 0), zero));
}

fn ordering(
    left: Decimal,
    right: Decimal,
    qsl_type: &str,
    base: ScalarLimits,
    short_bits: u64,
    expected_bits: u64,
    consumed_bits: u64,
) {
    let mut meter = Meter::new(base);
    assert_eq!(
        order_numbers(
            OrderingOperator::Less,
            OrderedOperands::Decimals(&left, &right),
            &mut meter
        ),
        Outcome::Completed(true)
    );
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 3);
    assert_eq!(meter.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(meter.consumed(LimitKind::IntegerBits), expected_bits);
    let mut qsl_limits = base;
    qsl_limits.work_units += 1;
    let (qsl, losses, qsl_meter) = qsl_binary(
        "<",
        qsl_type,
        qsl_type,
        "Boolean",
        left.clone(),
        right.clone(),
        qsl_limits,
    );
    assert!(matches!(qsl, Outcome::Completed(Value::Boolean(true))));
    assert!(losses.is_empty());
    assert_scalar_meter_agreement(&qsl_meter, &meter);
    let mut short_meter = Meter::new(ScalarLimits {
        integer_bits: short_bits,
        ..base
    });
    let kernel_short = order_numbers(
        OrderingOperator::Less,
        OrderedOperands::Decimals(&left, &right),
        &mut short_meter,
    );
    let Outcome::Incomplete(kernel_stop) = &kernel_short else {
        panic!("ordering runtime must stop at arithmetic: {kernel_short:?}");
    };
    let kernel_stop = kernel_stop.clone();
    denied(
        kernel_short,
        LimitKind::IntegerBits,
        ChargePoint::OrderingArithmetic,
        consumed_bits,
        expected_bits,
    );
    let qsl_short_limits = ScalarLimits {
        integer_bits: short_bits,
        work_units: base.work_units + 1,
        ..base
    };
    let (qsl_short, losses, qsl_meter) = qsl_binary(
        "<",
        qsl_type,
        qsl_type,
        "Boolean",
        left,
        right,
        qsl_short_limits,
    );
    let Outcome::Incomplete(qsl_stop) = &qsl_short else {
        panic!("ordering FSL must stop at arithmetic: {qsl_short:?}");
    };
    assert_eq!(*qsl_stop, kernel_stop);
    denied(
        qsl_short,
        LimitKind::IntegerBits,
        ChargePoint::OrderingArithmetic,
        consumed_bits,
        expected_bits,
    );
    assert!(losses.is_empty());
    assert_scalar_meter_agreement(&qsl_meter, &short_meter);
}

fn d20() {
    ordering(
        decimal(15, 1),
        decimal(2, 0),
        "Decimal[0,100;0,1;exact]",
        limits(6, 2, 1, 2, 3, 1),
        5,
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
        8,
        9,
        7,
    );
}

fn d22() {
    let one = decimal(1, 0);
    let ty = target(0, 1, 0, 1000, RoundingMode::Exact);
    let base = limits(3323, 1001, 1000, 2, 4, 1);
    let (outcome, meter) = rt(DecimalOperation::Multiply(&one, &one), &ty, base);
    let Outcome::Completed(value) = outcome else {
        panic!("D22 should complete: {outcome:?}");
    };
    assert_eq!(value.value().representation().scale(), 1000);
    assert_eq!(value.value().normalized(), one.normalized());
    assert!(value.loss().is_none());
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 4);
    agreement(
        "*",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        one.clone(),
        one.clone(),
        &ty,
        base,
    );
    denied(
        rt(
            DecimalOperation::Multiply(&one, &one),
            &ty,
            ScalarLimits {
                integer_bits: 3322,
                ..base
            },
        )
        .0,
        LimitKind::IntegerBits,
        ChargePoint::DecimalResultRetain,
        2,
        3323,
    );
    agreement(
        "*",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        one.clone(),
        one.clone(),
        &ty,
        ScalarLimits {
            integer_bits: 3322,
            ..base
        },
    );
    denied(
        rt(
            DecimalOperation::Multiply(&one, &one),
            &ty,
            ScalarLimits {
                scale_expansion: 999,
                ..base
            },
        )
        .0,
        LimitKind::ScaleExpansion,
        ChargePoint::DecimalResultRetain,
        0,
        1000,
    );
    agreement(
        "*",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        "Decimal[0,1;0,1000;exact]",
        one.clone(),
        one,
        &ty,
        ScalarLimits {
            scale_expansion: 999,
            ..base
        },
    );
}

fn d23() {
    let one = decimal(1, 0);
    let ty = target(0, 1, 0, u64::from(u32::MAX), RoundingMode::Exact);
    let base = limits(u64::MAX, 64, u64::from(u32::MAX), 2, 4, 1);
    denied(
        rt(DecimalOperation::Multiply(&one, &one), &ty, base).0,
        LimitKind::DecimalDigits,
        ChargePoint::DecimalResultRetain,
        2,
        4_294_967_296,
    );
    agreement(
        "*",
        "Decimal[0,1;0,4294967295;exact]",
        "Decimal[0,1;0,4294967295;exact]",
        "Decimal[0,1;0,4294967295;exact]",
        one.clone(),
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
    let (outcome, meter) = rt(DecimalOperation::Divide(&two, &three), &rounded, base);
    let Outcome::Completed(result) = outcome else {
        panic!("D24 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(67, 2).representation()
    );
    let loss = result.loss().expect("D24 rounds");
    assert_eq!(loss.exact_numerator(), &Integer::from(2_i64));
    assert_eq!(loss.exact_denominator(), Integer::from(3_i64));
    assert_eq!(loss.rounded_coefficient(), &Integer::from(67_i64));
    assert_eq!(loss.rounded_scale(), 2);
    assert_eq!(loss.mode(), RoundingMode::NearestEven);
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 5);

    denied(
        rt(
            DecimalOperation::Divide(&two, &three),
            &rounded,
            ScalarLimits {
                scale_expansion: 1,
                ..base
            },
        )
        .0,
        LimitKind::ScaleExpansion,
        ChargePoint::DecimalScaleExpansion,
        0,
        2,
    );

    let exact = target(0, 100, 2, 2, RoundingMode::Exact);
    let (outcome, meter) = rt(DecimalOperation::Divide(&two, &three), &exact, base);
    assert!(matches!(
        outcome,
        Outcome::Refused(Refusal::InexactDecimal { .. })
    ));
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 3);

    let rational = Rational::new(Integer::from(2_i64), Integer::from(3_i64))
        .expect("2/3 has a nonzero denominator");
    for (result_type, target, run_limits) in [
        ("Decimal[0,100;2,2;nearest-even]", &rounded, base),
        (
            "Decimal[0,100;2,2;nearest-even]",
            &rounded,
            ScalarLimits {
                scale_expansion: 1,
                ..base
            },
        ),
        ("Decimal[0,100;2,2;exact]", &exact, base),
    ] {
        let (kernel, kernel_meter) = rt(DecimalOperation::Divide(&two, &three), target, run_limits);
        let qsl_limits = ScalarLimits {
            work_units: run_limits.work_units + 1,
            ..run_limits
        };
        let (qsl, losses, qsl_meter) = qsl_convert(
            "Rational[0,2;1,3]",
            result_type,
            Value::Rational(rational.clone()),
            qsl_limits,
        );
        assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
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
    PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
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
    let base = limits(9, 4, 0, 2, 4, 1);
    for (result_type, mode) in [
        ("Decimal[-9,9;0,0;toward-zero]", RoundingMode::TowardZero),
        ("Decimal[-9,9;0,0;exact]", RoundingMode::Exact),
    ] {
        let ty = target(-9, 9, 0, 0, mode);
        let (outcome, meter) = rt(DecimalOperation::Multiply(&left, &right), &ty, base);
        decimal_result(outcome, 3, 0, false);
        assert_eq!(meter.consumed(LimitKind::WorkUnits), 4);
        assert!(meter
            .admitted_charges()
            .iter()
            .all(|charge| charge.point != ChargePoint::DecimalRounding));
        denied(
            rt(
                DecimalOperation::Multiply(&left, &right),
                &ty,
                ScalarLimits {
                    work_units: 3,
                    ..base
                },
            )
            .0,
            LimitKind::WorkUnits,
            ChargePoint::DecimalResultRetain,
            3,
            1,
        );
        denied(
            rt(
                DecimalOperation::Multiply(&left, &right),
                &ty,
                ScalarLimits {
                    integer_bits: 8,
                    ..base
                },
            )
            .0,
            LimitKind::IntegerBits,
            ChargePoint::DecimalArithmetic,
            7,
            9,
        );
        let (qsl, losses, qsl_meter) = qsl_decimal_literal(
            "decimal(100,2) * decimal(3,0)",
            result_type,
            ScalarLimits {
                work_units: base.work_units + 1,
                ..base
            },
        )
        .expect("S4 admits D26 Decimal literals");
        let (kernel, kernel_meter) = rt(DecimalOperation::Multiply(&left, &right), &ty, base);
        assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
        for limited in [
            ScalarLimits {
                work_units: 3,
                ..base
            },
            ScalarLimits {
                integer_bits: 8,
                ..base
            },
        ] {
            let (qsl, losses, qsl_meter) = qsl_decimal_literal(
                "decimal(100,2) * decimal(3,0)",
                result_type,
                ScalarLimits {
                    work_units: limited.work_units + 1,
                    ..limited
                },
            )
            .expect("S4 admits D26 Decimal literals with a limited meter");
            let (kernel, kernel_meter) =
                rt(DecimalOperation::Multiply(&left, &right), &ty, limited);
            assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
        }
    }
}

fn d27() {
    let left = decimal(1200, 3);
    let right = decimal(7, 0);
    let ty = target(-1000, 1000, 0, 1, RoundingMode::NearestEven);
    let base = limits(11, 4, 2, 2, 5, 1);
    let (outcome, meter) = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    let Outcome::Completed(result) = outcome else {
        panic!("D27 should complete: {outcome:?}");
    };
    assert_eq!(
        result.value().representation(),
        decimal(2, 1).representation()
    );
    let loss = result.loss().expect("D27 rounds");
    assert_eq!(loss.exact_numerator(), &Integer::from(6_i64));
    assert_eq!(loss.exact_denominator(), Integer::from(35_i64));
    assert_eq!(loss.rounded_coefficient(), &Integer::from(2_i64));
    assert_eq!(loss.rounded_scale(), 1);
    assert_eq!(loss.mode(), RoundingMode::NearestEven);
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 5);
    denied(
        rt(
            DecimalOperation::Divide(&left, &right),
            &ty,
            ScalarLimits {
                scale_expansion: 1,
                ..base
            },
        )
        .0,
        LimitKind::ScaleExpansion,
        ChargePoint::DecimalScaleExpansion,
        0,
        2,
    );
    let (qsl, losses, qsl_meter) = qsl_decimal_literal(
        "decimal(1200,3) / decimal(7,0)",
        "Decimal[-1000,1000;0,1;nearest-even]",
        ScalarLimits {
            work_units: base.work_units + 1,
            ..base
        },
    )
    .expect("S4 admits D27 Decimal literals");
    let (kernel, kernel_meter) = rt(DecimalOperation::Divide(&left, &right), &ty, base);
    assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
    let limited = ScalarLimits {
        scale_expansion: 1,
        ..base
    };
    let (qsl, losses, qsl_meter) = qsl_decimal_literal(
        "decimal(1200,3) / decimal(7,0)",
        "Decimal[-1000,1000;0,1;nearest-even]",
        ScalarLimits {
            work_units: limited.work_units + 1,
            ..limited
        },
    )
    .expect("S4 admits D27 Decimal literals with a limited meter");
    let (kernel, kernel_meter) = rt(DecimalOperation::Divide(&left, &right), &ty, limited);
    assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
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
    let (outcome, _, _) = qsl_decimal_literal(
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
            0, 10, 0, 5,
        ),
        (
            "Decimal[0,100;2,2]",
            "Decimal[0,100;2,2;exact]",
            "function f using v(q: Rational[0,2;1,3]): Decimal[0,100;2,2;exact] pure { convert<Decimal[0,100;2,2]>(q) }\n",
            0, 100, 2, 50,
        ),
        (
            "Decimal[-100,100;2,2]",
            "Decimal[-100,100;2,2;exact]",
            "dimension Length;\nunit m : Length = rational(1, 1);\ntype P = Quantity<m, Decimal[-100,100;2,2]>;\nfunction f using v(q: P): P pure { q }\n",
            -100, 100, 2, 75,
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
        let graph = PackageDeclarations::assemble(
            exact_parsed.source().reference().clone(),
            "ir-1344".to_owned(),
            unit,
            SelectedModels::default(),
            Vec::new(),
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
            rt(DecimalOperation::Round(&witness), &ty, UNLIMITED).0,
            coefficient,
            u32::try_from(scale).unwrap(),
            false,
        );

        if index == 1 {
            let package = CheckedPackage::link(graph);
            let input = Rational::new(Integer::from(1_i64), Integer::from(2_i64)).unwrap();
            let mut qsl_meter = Meter::new(UNLIMITED);
            let evaluated = package
                .call(
                    &QualifiedName::unqualified("f").unwrap(),
                    vec![Value::Rational(input)],
                    &ObjectEnvironment::default(),
                    &mut qsl_meter,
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
            let (kernel, kernel_meter) = rt(DecimalOperation::Divide(&one, &two), &ty, UNLIMITED);
            assert!(
                matches!(&kernel, Outcome::Completed(result) if result.value().representation() == decimal(50, 2).representation() && result.loss().is_none())
            );
            assert_decimal_agreement(kernel, &kernel_meter, qsl, &losses, &qsl_meter);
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
    let base = limits(5, 2, 0, 1, 4, 0);
    for limit in [
        base,
        ScalarLimits {
            work_units: 3,
            ..base
        },
    ] {
        conversion_agreement_limited(
            decimal(25, 1),
            "Decimal[25,25;1,1;exact]",
            "Decimal[-2,2;0,0;nearest-away]",
            &ty,
            limit,
        );
    }
}
