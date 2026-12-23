// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original IEEE arithmetic and width conversion through checked FSL routes.

#[path = "support/family_checked_ieee_source.rs"]
mod family_checked_ieee_source;
#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{
    IeeeOperation, IeeeResult, IeeeValue, IeeeWidth, Outcome, RoundingMode, Value,
    convert_ieee_width, evaluate_ieee,
};
use filament_semantic_value::loss::ValueLoss;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_semantics::model::object_environment::ObjectEnvironment;
use ix_trace_rs::trace;

#[derive(Clone, Copy)]
enum Width {
    Single,
    Double,
}

impl Width {
    fn name(self) -> &'static str {
        match self {
            Self::Single => "Float32",
            Self::Double => "Float64",
        }
    }

    fn value(self, single: u32, double: u64) -> IeeeValue {
        match self {
            Self::Single => IeeeValue::binary32(single),
            Self::Double => IeeeValue::binary64(double),
        }
    }
}

/// Bit patterns authored for both widths: ordinary, inexact, overflowing, subnormal,
/// zero and not-a-number operands.
const OPERANDS: [(&str, u32, u64); 8] = [
    ("one", 0x3f80_0000, 0x3ff0_0000_0000_0000),
    ("three", 0x4040_0000, 0x4008_0000_0000_0000),
    ("tenth", 0x3dcc_cccd, 0x3fb9_9999_9999_999a),
    ("maximum", 0x7f7f_ffff, 0x7fef_ffff_ffff_ffff),
    ("tiny", 0x0000_0001, 0x0000_0000_0000_0001),
    ("zero", 0x0000_0000, 0x0000_0000_0000_0000),
    ("infinity", 0x7f80_0000, 0x7ff0_0000_0000_0000),
    ("nan", 0x7fc0_0000, 0x7ff8_0000_0000_0000),
];

const PAIRS: [(usize, usize); 9] = [
    (0, 1),
    (2, 1),
    (3, 3),
    (3, 2),
    (4, 1),
    (0, 5),
    (5, 5),
    (6, 6),
    (7, 0),
];

const OPERATORS: [(&str, &str); 4] = [
    ("add", "+"),
    ("subtract", "-"),
    ("multiply", "*"),
    ("divide", "/"),
];

fn mode_suffix(mode: RoundingMode) -> String {
    mode.as_str().replace('-', "_")
}

fn observe_ieee(outcome: Outcome<IeeeResult>) -> (Outcome<Value>, Vec<ValueLoss>) {
    match outcome {
        Outcome::Completed(result) => {
            let flags = result.flags();
            let losses = if flags.is_empty() {
                Vec::new()
            } else {
                vec![ValueLoss::IeeeFlags(flags)]
            };
            (Outcome::Completed(Value::Float(result.value())), losses)
        }
        Outcome::Stopped(stop) => (Outcome::Stopped(stop), Vec::new()),
    }
}

fn assert_ieee_outcome(actual: &Outcome<Value>, expected: &Outcome<Value>, context: &str) {
    match (actual, expected) {
        (Outcome::Completed(Value::Float(actual)), Outcome::Completed(Value::Float(expected))) => {
            assert_eq!(actual, expected, "{context} value");
        }
        (Outcome::Stopped(actual), Outcome::Stopped(expected)) => {
            assert_eq!(actual, expected, "{context} stop");
        }
        (actual, expected) => panic!("{context}: actual {actual:?}, expected {expected:?}"),
    }
}

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn original_ieee_arithmetic_and_width_conversion_use_owned_bounds() {
    let mut source = String::from(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n",
    );
    for width in [Width::Single, Width::Double] {
        for mode in RoundingMode::ALL {
            for (operation, symbol) in OPERATORS {
                let name = format!("{operation}_{}_{}", width.name(), mode_suffix(mode));
                let ty = format!("{}[{}]", width.name(), mode.as_str());
                source.push_str(&format!(
                    "function {name} using v(a: {ty}, b: {ty}): {ty} pure {{ a {symbol} b }}\n"
                ));
            }
        }
    }
    for (from, to) in [
        (Width::Single, Width::Double),
        (Width::Double, Width::Single),
    ] {
        for mode in RoundingMode::ALL {
            let name = format!(
                "convert_{}_{}_{}",
                from.name(),
                to.name(),
                mode_suffix(mode)
            );
            source.push_str(&format!(
                "function {name} using v(a: {}[{m}]): {}[{m}] pure {{ convert<{}[{m}]>(a) }}\n",
                from.name(),
                to.name(),
                to.name(),
                m = mode.as_str()
            ));
        }
    }
    let checked = family_checked_ieee_source::checked(&source);

    for width in [Width::Single, Width::Double] {
        for mode in RoundingMode::ALL {
            for (operation, _) in OPERATORS {
                let name = format!("{operation}_{}_{}", width.name(), mode_suffix(mode));
                for (left, right) in PAIRS {
                    let left_value = width.value(OPERANDS[left].1, OPERANDS[left].2);
                    let right_value = width.value(OPERANDS[right].1, OPERANDS[right].2);
                    let exact_owner = support::request_owner::RequestOwner::new();
                    let exact = evaluate_ieee(
                        match operation {
                            "add" => IeeeOperation::Add(left_value, right_value),
                            "subtract" => IeeeOperation::Subtract(left_value, right_value),
                            "multiply" => IeeeOperation::Multiply(left_value, right_value),
                            "divide" => IeeeOperation::Divide(left_value, right_value),
                            _ => unreachable!("selected IEEE operation"),
                        },
                        mode,
                        &exact_owner.bounds,
                        &exact_owner.workspace,
                    )
                    .expect("same-width IEEE operands are well typed");
                    let (expected, expected_losses) = observe_ieee(exact);
                    let owner = support::request_owner::RequestOwner::new();
                    let evaluation = checked
                        .call(
                            &QualifiedName::unqualified(
                                name.clone(),
                                &owner.bounds,
                                &owner.workspace,
                            )
                            .expect("function name"),
                            vec![Value::Float(left_value), Value::Float(right_value)],
                            &ObjectEnvironment::default(),
                            &mut owner.eval_context(),
                        )
                        .expect("checked IEEE arithmetic route");
                    let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
                        panic!(
                            "{name} {} / {} evaluates in value family",
                            OPERANDS[left].0, OPERANDS[right].0
                        );
                    };
                    assert_ieee_outcome(
                        &outcome,
                        &expected,
                        &format!("{name} {left}/{right} exact outcome"),
                    );
                    assert_eq!(evaluation.losses.len(), expected_losses.len());
                    for (actual, expected) in evaluation.losses.iter().zip(&expected_losses) {
                        assert_eq!(&actual.loss, expected, "{name} {left}/{right} loss");
                    }
                    assert_eq!(
                        evaluation.location.is_none(),
                        matches!(&outcome, Outcome::Completed(_)),
                        "{name} {left}/{right} source location matches typed outcome"
                    );
                    if (left, right) == (0, 1) && operation != "divide" {
                        let Outcome::Completed(Value::Float(value)) = outcome else {
                            panic!("{name} exact one/three result: {outcome:?}");
                        };
                        let required = match (width, operation) {
                            (Width::Single, "add") => IeeeValue::binary32(0x4080_0000),
                            (Width::Double, "add") => IeeeValue::binary64(0x4010_0000_0000_0000),
                            (Width::Single, "subtract") => IeeeValue::binary32(0xc000_0000),
                            (Width::Double, "subtract") => {
                                IeeeValue::binary64(0xc000_0000_0000_0000)
                            }
                            (Width::Single, _) => IeeeValue::binary32(0x4040_0000),
                            (Width::Double, _) => IeeeValue::binary64(0x4008_0000_0000_0000),
                        };
                        assert_eq!(value, required, "{name} exact one/three result");
                    }
                }
            }
        }
    }

    for (from, to) in [
        (Width::Single, Width::Double),
        (Width::Double, Width::Single),
    ] {
        for mode in RoundingMode::ALL {
            let name = format!(
                "convert_{}_{}_{}",
                from.name(),
                to.name(),
                mode_suffix(mode)
            );
            for (operand, single, double) in OPERANDS {
                let source_value = from.value(single, double);
                let exact_owner = support::request_owner::RequestOwner::new();
                let exact = convert_ieee_width(
                    source_value,
                    match to {
                        Width::Single => IeeeWidth::Binary32,
                        Width::Double => IeeeWidth::Binary64,
                    },
                    mode,
                    &exact_owner.bounds,
                    &exact_owner.workspace,
                );
                let (expected, expected_losses) = observe_ieee(exact);
                let owner = support::request_owner::RequestOwner::new();
                let evaluation = checked
                    .call(
                        &QualifiedName::unqualified(name.clone(), &owner.bounds, &owner.workspace)
                            .expect("function name"),
                        vec![Value::Float(source_value)],
                        &ObjectEnvironment::default(),
                        &mut owner.eval_context(),
                    )
                    .expect("checked IEEE conversion route");
                let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
                    panic!("{name} {operand} evaluates in value family");
                };
                assert_ieee_outcome(
                    &outcome,
                    &expected,
                    &format!("{name} {operand} exact outcome"),
                );
                assert_eq!(evaluation.losses.len(), expected_losses.len());
                for (actual, expected) in evaluation.losses.iter().zip(&expected_losses) {
                    assert_eq!(&actual.loss, expected, "{name} {operand} loss");
                }
                assert_eq!(
                    evaluation.location.is_none(),
                    matches!(&outcome, Outcome::Completed(_)),
                    "{name} {operand} source location matches typed outcome"
                );
            }
        }
    }
}
