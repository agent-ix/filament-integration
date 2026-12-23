// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source checking and separate native value refusal observations for TC-187.

mod support;

use filament_exact::{IllTyped, IllTypedCause, Integer, Quantity, Rational};
use filament_semantic_value::{
    checking::CheckingLimits,
    location::{ExpressionLocation, ExpressionOwner},
    quantity::{QuantityOperation, QuantityRefusal, UnitTable, evaluate_quantity},
    unit::{NominalUnitForm, Unit},
};
use filament_specification::{TestCase, vectors_of};
use fsl_foundation::SourceIdentity;
use fsl_model_intake::package_input;
use fsl_semantics::{
    check::{CheckCause, PackageDeclarations},
    model::{
        accounting::ModelNormalizationLimits,
        intake::{SelectedModels, admit_unit},
    },
};
use ix_trace_rs::trace;
use serde_json::{Value, json};

const LT: &str =
    "dimension L; dimension T; unit m : L = rational(1, 1); unit s : T = rational(1, 1);";
const TEMPERATURE: &str = "dimension Temperature; unit K : Temperature = rational(1, 1); unit degC : Temperature = rational(1, 1) * K + decimal(27315, 2); unit degF : Temperature = rational(5, 9) * K + rational(45967, 180);";

fn vector(id: &str, inputs: &str, expected: &str) {
    let rows: Vec<_> = vectors_of(TestCase::Tc187)
        .filter(|row| row.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!("exactly one public row {id}: {rows:?}")
    };
    assert_eq!(row.inputs, inputs, "{id} complete input");
    assert_eq!(row.expected, expected, "{id} complete expectation");
}

fn model_document() -> Vec<u8> {
    let bytes =
        std::fs::read(support::fsl_root().join("tests/fixtures/spine-model.semantic-ir.json"))
            .expect("owner model fixture");
    let mut model: Value = serde_json::from_slice(&bytes).expect("owner model JSON");
    assert_eq!(model["package"]["identity"], "acme/orders");
    let origin = model["types"][0]["origin"].clone();
    model["dimensions"] = json!([{"identity":"ix://acme/orders/dimension/L", "name":"L", "base":true, "terms":[], "origin":origin}]);
    model["units"] = json!([{"identity":"ix://acme/orders/unit/m", "name":"m", "dimension":"ix://acme/orders/dimension/L", "scale":"1", "offset":"0", "origin":origin}]);
    serde_json::to_vec(&model).expect("model serialization")
}

fn assemble(declarations: &str, expression: &str, imported: bool) -> (String, PackageDeclarations) {
    let owner = support::request_owner::RequestOwner::new();
    let selection = if imported {
        "model M = \"acme/orders\";"
    } else {
        ""
    };
    let text = format!(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n{selection}\n{declarations}\nfunction bad using v(): Boolean pure {{ {expression} = 1 m }}"
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        SourceIdentity::new("agent-ix", "tc187-p8-refusals"),
        "tc187-p8-refusals.native",
        text.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let forms = fsl_forms::build_unit(&parsed).expect("source forms");
    let models = if imported {
        let document = model_document();
        admit_unit(
            &forms.selections().models,
            &package_input([document.as_slice()], &owner.bounds, &owner.workspace)
                .expect("model identity"),
            ModelNormalizationLimits::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("selected model admission")
    } else {
        SelectedModels::default()
    };
    let assembled = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "agent-ix/tc187-p8-refusals".to_owned(),
        forms,
        models,
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("source assembly");
    (text, assembled)
}

fn declared<'a>(package: &'a PackageDeclarations, text: &str, name: &str) -> &'a Unit {
    let keys: Vec<_> = package
        .nominal_spans
        .iter()
        .filter(|(_, span)| &text[span.start..span.end] == name)
        .map(|(key, _)| key.clone())
        .collect();
    let [key] = keys.as_slice() else {
        panic!("one declared unit {name}: {keys:?}")
    };
    package
        .units
        .unit(key.clone())
        .expect("original native unit")
}

fn check(text: &str, package: PackageDeclarations, expression: &str, cause: IllTypedCause) {
    let regions = package.regions();
    let source = package.source.clone();
    let refusals = package
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect_err("invalid source must refuse checking");
    let [refusal] = refusals.as_slice() else {
        panic!("one original refusal: {refusals:?}");
    };
    assert_eq!(
        refusal.location,
        ExpressionLocation::at(
            ExpressionOwner::Body {
                function: "bad".to_owned(),
                index: 0
            },
            &[0]
        )
    );
    assert!(matches!(
        refusal.cause.as_ref(),
        CheckCause::IllTyped(actual) if *actual == cause
    ));
    let expected = if cause == IllTypedCause::OperatorIneligible {
        "ill_typed/operator-ineligible"
    } else {
        "ill_typed/type-mismatch"
    };
    assert_eq!(
        refusal.cause.catalog_code().map(|code| code.to_string()),
        Some(expected.to_owned())
    );
    let region = regions
        .region(&refusal.location)
        .expect("original expression region");
    assert_eq!(region.source(), &source);
    let start = text.rfind(expression).expect("original expression");
    assert_eq!(
        (region.start(), region.end()),
        (
            u64::try_from(start).expect("start"),
            u64::try_from(start + expression.len()).expect("end")
        )
    );
}

#[derive(Clone, Copy, Debug)]
enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
}

impl Operator {
    fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Power => "^",
        }
    }
}

fn native(
    package: &PackageDeclarations,
    left: &Unit,
    right: &Unit,
    operator: Operator,
    cause: IllTypedCause,
) {
    let owner = support::request_owner::RequestOwner::new();
    let table = UnitTable::declared(&package.units, &owner.bounds, &owner.workspace)
        .expect("declaration unit table admits under the request owner");
    let a_value = Rational::from_parts(
        &Integer::one(),
        &Integer::one(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("unit value admits");
    let b_value = Rational::from_parts(
        &Integer::one(),
        &Integer::one(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("unit value admits");
    let a = Quantity::new(a_value, left.id());
    let b = Quantity::new(b_value, right.id());
    let exponent = Integer::from(2_u64);
    let a = table.resolve(&a).expect("original left unit ID");
    let b = table.resolve(&b).expect("original right unit ID");
    let operation = match operator {
        Operator::Add => QuantityOperation::Add(a, b),
        Operator::Subtract => QuantityOperation::Subtract(a, b),
        Operator::Multiply => QuantityOperation::Multiply(a, b),
        Operator::Divide => QuantityOperation::Divide(a, b),
        Operator::Power => QuantityOperation::Power(a, &exponent),
    };
    assert_eq!(
        evaluate_quantity(operation, &owner.bounds, &owner.workspace),
        Err(QuantityRefusal::IllTyped(IllTyped { cause })),
        "{operator:?}"
    );
}

#[trace("FSpec-TC-187", "TC-108")]
#[test]
fn incompatible_length_and_time_refuse_at_original_addition() {
    vector(
        "U03",
        "Add `1 m` to `1 s` where `s` has time dimension `T`",
        "`refused { code: ill_typed }` for incompatible dimensions before arithmetic",
    );
    let expression = "1 m + 1 s";
    let (text, package) = assemble(LT, expression, false);
    native(
        &package,
        declared(&package, &text, "m"),
        declared(&package, &text, "s"),
        Operator::Add,
        IllTypedCause::IncompatibleDimensions,
    );
    check(&text, package, expression, IllTypedCause::TypeMismatch);
}

#[trace("FSpec-TC-187", "TC-108")]
#[test]
fn all_ten_affine_arithmetic_cases_refuse_before_value_charges() {
    vector(
        "U05",
        "Add, subtract, multiply, divide or raise a `degC`/`degF` value to a power",
        "`refused { code: ill_typed }` because nonzero-offset points have no implicit difference-unit arithmetic",
    );
    for name in ["degC", "degF"] {
        for operator in [
            Operator::Add,
            Operator::Subtract,
            Operator::Multiply,
            Operator::Divide,
            Operator::Power,
        ] {
            let expression = if matches!(operator, Operator::Power) {
                format!("1 {name} ^ 2")
            } else {
                format!("1 {name} {} 1 {name}", operator.symbol())
            };
            let (text, package) = assemble(&format!("{LT}{TEMPERATURE}"), &expression, false);
            let point = declared(&package, &text, name);
            let (scale_n, scale_d, offset_n, offset_d) = if name == "degC" {
                (1_u64, 1_u64, 5463_u64, 20_u64)
            } else {
                (5, 9, 45967, 180)
            };
            let owner = support::request_owner::RequestOwner::new();
            assert_eq!(
                point.canonical().scale(),
                &Rational::from_parts(
                    &Integer::from(scale_n),
                    &Integer::from(scale_d),
                    &owner.bounds,
                    &owner.workspace,
                )
                .expect("nonzero scale denominator")
            );
            assert_eq!(
                point.canonical().offset(),
                &Rational::from_parts(
                    &Integer::from(offset_n),
                    &Integer::from(offset_d),
                    &owner.bounds,
                    &owner.workspace,
                )
                .expect("nonzero offset denominator")
            );
            native(
                &package,
                point,
                point,
                operator,
                IllTypedCause::AffineUnitArithmetic,
            );
            let cause = if matches!(operator, Operator::Power) {
                IllTypedCause::OperatorIneligible
            } else {
                IllTypedCause::TypeMismatch
            };
            check(&text, package, &expression, cause);
        }
    }
}

#[trace("FSpec-TC-187", "TC-108")]
#[test]
fn same_named_base_dimensions_keep_distinct_actual_owners() {
    vector(
        "U09",
        "Use a base-dimension name/shape equal to `L` but a different I04 semantic-node key",
        "`refused { code: ill_typed }` as incompatible despite structural resemblance",
    );
    let expression = "1 m + 1 M::m";
    let (text, package) = assemble(
        "dimension L; unit m : L = rational(1, 1);",
        expression,
        true,
    );
    let local = declared(&package, &text, "m");
    let imported: Vec<_> = package
        .units
        .units()
        .filter(|unit| unit.id() != local.id())
        .collect();
    let [imported] = imported.as_slice() else {
        panic!("one imported root: {imported:?}")
    };
    assert_ne!(local.id(), imported.id());
    assert_ne!(local.dimension_node(), imported.dimension_node());
    let owner = support::request_owner::RequestOwner::new();
    let table = UnitTable::declared(&package.units, &owner.bounds, &owner.workspace)
        .expect("declaration unit table admits under the request owner");
    for unit in [local, *imported] {
        let node = table
            .nominal_node(&unit.dimension_node())
            .expect("actual dimension declaration");
        assert_eq!(
            node.declaration
                .qualified_declaration
                .last()
                .map(String::as_str),
            Some("L")
        );
        assert_eq!(
            node.form,
            NominalUnitForm::Dimension {
                base: true,
                terms: Vec::new()
            }
        );
        assert_eq!(
            unit.dimension().exponents().collect::<Vec<_>>(),
            vec![(unit.dimension_node(), &Integer::one())]
        );
        assert_eq!(
            unit.canonical().scale(),
            &Rational::from_parts(
                &Integer::one(),
                &Integer::one(),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("unit scale admits")
        );
        assert_eq!(
            unit.canonical().offset(),
            &Rational::from_parts(
                &Integer::zero(),
                &Integer::one(),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("unit offset admits")
        );
        assert_eq!(unit.root(), unit.key());
    }
    native(
        &package,
        local,
        imported,
        Operator::Add,
        IllTypedCause::IncompatibleDimensions,
    );
    check(&text, package, expression, IllTypedCause::TypeMismatch);
}
