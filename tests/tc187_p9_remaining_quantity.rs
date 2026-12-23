// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original affine, comparison and compound quantity operation boundaries.
#[path = "support/family_function_selection.rs"]
mod family_function_selection;
#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/oracle_observation.rs"]
mod oracle_observation;
#[allow(
    dead_code,
    reason = "shared support is also used by other independent quantity targets"
)]
#[path = "support/tc187_p9_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;
use filament_eval::FamilyOutcome;
use filament_exact::{Integer, LimitKind, Outcome, Rational, Stop, Value, ValueLimits};
use ix_trace_rs::trace;
const EXTRA:&str="unit inch : Distance = rational(127,5000) * m;
 dimension Area = Distance ^ 2; unit m2 : Area = rational(1,1); unit cm2 : Area = rational(1,10000) * m2;
 dimension Mass; unit kg : Mass = rational(1,1);
 dimension Torque = Mass * Distance ^ 2 / Duration ^ 2; unit N_m : Torque = rational(1,1);
 dimension Energy = Mass * Distance ^ 2 / Duration ^ 2; unit J : Energy = rational(1,1);
 dimension Temperature; unit K : Temperature = rational(1,1);
 unit degC : Temperature = rational(1,1) * K + rational(5463,20);
 unit degF : Temperature = rational(5,9) * K + rational(45967,180);
 unit rev : Temperature = rational(-1,1) * K;
 unit u1 : Temperature = rational(1,1) * K + rational(10,1);
 unit u2 : Temperature = rational(1,1) * u1 + rational(-10,1);
 unit u3 : Temperature = rational(1,1) * degC;";
const FUNCTIONS:&str="
 function offsetCancelled using v(): Quantity<u2> pure { 1 u2 + 2 u2 }
 function celsiusOrder using v(): Boolean pure { 1 degC < 2 degC }
 function reversedOrder using v(): Boolean pure { 1 rev < 2 rev }
 function celsiusEqual using v(): Boolean pure { 1 degC = 1 degC }

 function product using v(): Boolean pure { 1 cm * 1 inch = 1 cm * 1 inch }
 function areaMetres using v(): Quantity<m2> pure { let area = 2 m ^ 2 in convert<Quantity<m2>>(area) }
 function areaCentimetres using v(): Quantity<cm2> pure { let area = 2 m ^ 2 in convert<Quantity<cm2>>(area) }
";
#[trace(
    "TC-106",
    "IT-019-SC-04",
    "FSpec-TC-187",
    "FSpec-FR-142-AC-1",
    "FSpec-FR-142-AC-2",
    "FSpec-FR-142-AC-5",
    "FSpec-FR-142-AC-6",
    "FSpec-FR-142-AC-9",
    "FSpec-FR-142-AC-7"
)]
#[test]
fn original_quantity_boundaries_preserve_composed_units_and_adverse_stops() {
    for (id, input, expectation) in [
        ("U20", "1 u2 + 2 u2", "3 u2"),
        ("U22", "4 m^2", "40000"),
        ("U23", "1 degC < 2 degC", "false"),
        ("U25", "kg*m^2*s^-2", "1 J"),
        ("U27", "1 cm / 0 cm", "undefined"),
        ("U28", "1 cm * 1 in", "127/500000"),
    ] {
        source::bind(id, &[input], &[expectation]);
    }
    let original = source::original_with(EXTRA, FUNCTIONS);
    for name in [
        "offsetCancelled",
        "celsiusOrder",
        "reversedOrder",
        "celsiusEqual",
        "product",
    ] {
        let owner = support::request_owner::RequestOwner::new();
        check_operation(
            &original,
            name,
            &source::evaluate(&original, name, name == "product", &owner),
            &owner,
        );
    }
    let owner = support::request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits: 13,
        ..support::request_owner::test_value_limits()
    });
    let stopped = source::evaluate(&original, "product", true, &owner);
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 13,
            ..
        }))
    ));
}
fn check_operation(
    original: &source::Original,
    name: &str,
    evaluation: &filament_eval::Evaluation,
    owner: &support::request_owner::RequestOwner,
) {
    let FamilyOutcome::Evaluated(outcome) = &evaluation.outcome else {
        panic!("quantity operation family");
    };
    assert!(evaluation.losses.is_empty());
    if name == "offsetCancelled" {
        let Outcome::Completed(Value::Quantity(q)) = outcome else {
            panic!("nonaffine sibling must complete: {outcome:?}");
        };
        assert_eq!(
            q.magnitude(),
            &Rational::from_parts(
                &Integer::from(3_i64),
                &Integer::from(1_i64),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("integer result admits")
        );
        assert_eq!(
            q.unit(),
            &original
                .units
                .declared_unit_id(original.keys["u2"].clone())
                .expect("source u2")
        );
        assert!(
            !original
                .units
                .unit(original.keys["u2"].clone())
                .expect("u2 graph unit")
                .is_affine()
        );
        assert!(evaluation.location.is_none());
        return;
    }
    if name == "product" {
        let Outcome::Completed(Value::Quantity(q)) = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!(
            q.magnitude(),
            &Rational::from_parts(
                &Integer::from(127_i64),
                &Integer::from(500_000_i64),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("independent product admits")
        );
        assert!(q.unit().compound_terms().is_some());
        assert!(evaluation.location.is_none());
    } else {
        let Outcome::Completed(Value::Boolean(actual)) = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!(*actual, name != "reversedOrder");
        assert!(evaluation.location.is_none());
    }
}

fn refused_source(expression: &str, result: &str, nonzero: bool) -> fsl_forms::Expression {
    use filament_semantic_value::checking::CheckingLimits;
    use fsl_semantics::check::{CheckCause, Obligation, PackageDeclarations};
    let functions = format!("function refused using v(): {result} pure {{ {expression} }}");
    let text = source::source_text(EXTRA, &functions);
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "quantity-operations"),
        "quantity-operations.native",
        text.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("refused original source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let reference = parsed.source().reference().clone();
    let forms = fsl_forms::build_unit(&parsed).expect("refused original source forms");
    let body = forms
        .forms()
        .iter()
        .find_map(|form| match form.form() {
            fsl_forms::DeclarationForm::Function(f) => Some(f.body.clone()),
            _ => None,
        })
        .expect("original refused body");
    let request_owner = support::request_owner::RequestOwner::new();
    let declarations = PackageDeclarations::assemble(
        reference.clone(),
        "agent-ix/quantity-operations".to_owned(),
        forms,
        fsl_semantics::model::intake::SelectedModels::default(),
        Vec::new(),
        &request_owner.bounds,
        &request_owner.workspace,
    )
    .expect("original refusal declarations assemble");
    let regions = declarations.regions();
    let refusals = declarations
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect_err("no checked package published");
    let [refusal] = refusals.as_slice() else {
        panic!("one exact refusal: {refusals:?}");
    };
    if !nonzero {
        assert_eq!(
            refusal
                .cause
                .catalog_code()
                .expect("catalog code")
                .to_string(),
            "ill_typed/type-mismatch"
        );
    }
    match (nonzero, refusal.cause.as_ref()) {
        (true, CheckCause::Unproved(Obligation::Nonzero)) => {}
        (false, CheckCause::IllTyped(filament_exact::IllTypedCause::TypeMismatch)) => {}
        (true, _) => panic!("nonzero refusal must identify the unproved Nonzero obligation"),
        (false, _) => panic!("type refusal must identify ill_typed/type-mismatch"),
    }
    let region = regions
        .refusal_region(refusal)
        .expect("original refused source region");
    assert_eq!(region.source(), &reference);
    let start = usize::try_from(region.start()).expect("source start");
    let end = usize::try_from(region.end()).expect("source end");
    assert_eq!(
        &text[start..end],
        if nonzero { "1 cm / 0 cm" } else { expression }
    );
    body
}

#[trace(
    "TC-106",
    "IT-019-SC-04",
    "FSpec-TC-187",
    "FSpec-FR-142-AC-2",
    "FSpec-FR-142-AC-5",
    "FSpec-FR-142-AC-6",
    "FSpec-FR-142-AC-9",
    "FSpec-FR-142-AC-7"
)]
#[test]
fn original_static_controls_and_public_zero_division_expression_keep_distinct_axes() {
    use filament_exact::{
        IllTyped, IllTypedCause, Integer, Outcome, Quantity, Rational, SemanticStop, Undefined,
    };
    use filament_semantic_value::checking::{CheckMode, CheckingLimits};
    use filament_semantic_value::quantity::{
        QuantityOperation, QuantityRefusal, QuantityTarget, QuantityUnit, UnitTable,
    };
    use fsl_eval::value::CheckedPackageEvaluation;
    source::bind(
        "U20",
        &["1 u1 + 2 u1", "1 u3 * 1 m", "L(0,0,0,0,0,0)"],
        &["ill_typed"],
    );
    source::bind(
        "U22",
        &["1 N_m", "J", "L(0,0,0,0,0,0)"],
        &["dimension nodes differ"],
    );
    source::bind(
        "U23",
        &["0 degC < 32 degF", "0 degC == 32 degF", "L(0,0,0,0,0,0)"],
        &["distinct-unit"],
    );
    source::bind(
        "U27",
        &["1 cm / 0 cm", "L(1,0,0,2,2,0)", "L(1,0,0,2,1,0)"],
        &["undefined"],
    );
    let original = source::original_with(EXTRA, FUNCTIONS);
    for (expression, result) in [
        ("1 u1 + 2 u1", "Quantity<u1>"),
        ("1 u3 * 1 m", "Quantity<m>"),
        ("convert<Quantity<J>>(1 N_m)", "Quantity<J>"),
        ("0 degC < 32 degF", "Boolean"),
        ("0 degC = 32 degF", "Boolean"),
    ] {
        refused_source(expression, result, false);
    }
    let owner = support::request_owner::RequestOwner::new();
    let table = UnitTable::declared(&original.units, &owner.bounds, &owner.workspace)
        .expect("declared units admit");
    let q = |name, value| {
        Quantity::new(
            Rational::from_parts(
                &Integer::from(value),
                &Integer::from(1_i64),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("integer quantity admits"),
            original
                .units
                .declared_unit_id(original.keys[name].clone())
                .expect("genuine admitted unit"),
        )
    };
    for (left, right, operation, cause) in [
        (
            q("u1", 1_i64),
            q("u1", 2),
            0,
            IllTypedCause::AffineUnitArithmetic,
        ),
        (
            q("u3", 1),
            q("m", 1),
            1,
            IllTypedCause::AffineUnitArithmetic,
        ),
        (q("degC", 0), q("degF", 32), 2, IllTypedCause::DistinctUnits),
        (q("degC", 0), q("degF", 32), 3, IllTypedCause::DistinctUnits),
    ] {
        let left = table.resolve(&left).expect("original left unit");
        let right = table.resolve(&right).expect("original right unit");
        if operation < 2 {
            let operation = if operation == 0 {
                QuantityOperation::Add(left, right)
            } else {
                QuantityOperation::Multiply(left, right)
            };
            assert_eq!(
                filament_semantic_value::quantity::evaluate_quantity(
                    operation,
                    &owner.bounds,
                    &owner.workspace,
                ),
                Err(QuantityRefusal::IllTyped(IllTyped { cause }))
            );
        } else {
            let op = if operation == 2 {
                filament_exact::ComparisonOperator::Less
            } else {
                filament_exact::ComparisonOperator::Equal
            };
            assert_eq!(
                filament_semantic_value::quantity::compare_quantity(
                    op,
                    left,
                    right,
                    &owner.bounds,
                    &owner.workspace,
                ),
                Err(IllTyped { cause })
            );
        }
    }
    let torque = q("N_m", 1);
    let joule = q("J", 1);
    let target = table
        .resolve(&joule)
        .expect("source joule table unit")
        .unit();
    assert!(matches!(
        filament_semantic_value::quantity::convert_quantity(
            table.resolve(&torque).expect("torque unit"),
            target,
            &QuantityTarget::Exact,
            &owner.bounds,
            &owner.workspace
        ),
        Err(IllTyped {
            cause: IllTypedCause::IncompatibleDimensions
        })
    ));
    let body = refused_source("1 cm / 0 cm = 1 cm / 0 cm", "Boolean", true);
    let children = body.root().children();
    let [left, _] = children.as_slice() else {
        panic!("original equality children");
    };
    let expression = body
        .cut(left.id(), &std::collections::BTreeMap::new())
        .expect("original left divide expression");
    let checked = original
        .package
        .package()
        .checker_record()
        .check_expression(
            Vec::new(),
            &expression,
            None,
            CheckMode::Kernel,
            CheckingLimits::default(),
        )
        .expect("public original operation expression checks without total-function envelope");
    let owner = support::request_owner::RequestOwner::new();
    let mut context = owner.eval_context();
    let evaluation = original
        .package
        .package()
        .evaluate(
            &checked,
            Vec::new(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut context,
        )
        .expect("public original expression evaluates");
    assert!(evaluation.losses.is_empty());
    let FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::Semantic(
        SemanticStop::Undefined(Undefined::DivisionByZero),
    ))) = evaluation.outcome
    else {
        panic!("public original division outcome: {:?}", evaluation.outcome);
    };
    assert_eq!(
        evaluation.location.as_ref(),
        Some(checked.term().body().root().location())
    );
}

#[trace(
    "TC-106",
    "IT-019-SC-04",
    "FSpec-TC-187",
    "FSpec-FR-142-AC-2",
    "FSpec-FR-142-AC-4",
    "FSpec-FR-142-AC-6",
    "FSpec-FR-142-AC-10",
    "FSpec-FR-142-AC-7"
)]
#[test]
fn genuine_compound_values_keep_source_and_owner_conversion_evidence() {
    use filament_exact::{Integer, Outcome, Quantity, Rational, Stop, Value};
    use filament_semantic_value::quantity::{
        ConvertedValue, QuantityTarget, QuantityUnit, UnitTable,
    };
    let original = source::original_with(EXTRA, FUNCTIONS);
    source::bind("U22", &["4 m^2"], &["4 m2", "40000 cm2"]);
    source::bind(
        "U25",
        &["1 N_m", "kg*m^2*s^-2"],
        &["both explicit steps", "1 J"],
    );

    for (name, unit_name, expected) in [
        ("areaMetres", "m2", 4_i64),
        ("areaCentimetres", "cm2", 40_000),
    ] {
        let owner = support::request_owner::RequestOwner::new();
        let evaluation = source::evaluate(&original, name, false, &owner);
        let FamilyOutcome::Evaluated(Outcome::Completed(Value::Quantity(quantity))) =
            evaluation.outcome
        else {
            panic!("{name}: {:?}", evaluation.outcome);
        };
        let expected = Rational::from_parts(
            &Integer::from(expected),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("expected quantity magnitude admits");
        assert_eq!(quantity.magnitude(), &expected);
        assert_eq!(
            quantity.unit(),
            &original
                .units
                .declared_unit_id(original.keys[unit_name].clone())
                .unwrap()
        );
        assert!(evaluation.losses.is_empty());
        assert!(evaluation.location.is_none());
    }

    let owner = support::request_owner::RequestOwner::new();
    let mut table = UnitTable::declared(&original.units, &owner.bounds, &owner.workspace)
        .expect("declared units admit");
    let square_metre = original
        .units
        .compound_unit(
            &[(original.keys["m"].clone(), Integer::from(2_i64))],
            &owner.bounds,
            &owner.workspace,
        )
        .expect("owner square-metre compound");
    let square_metre_id = square_metre
        .id(
            filament_canonical::Limits::new(4096),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("compound identity")
        .expect("compound identity admitted");
    table
        .insert(
            QuantityUnit::Compound(square_metre),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("insert within bounds")
        .expect("compound unit identified");
    let area_magnitude = Rational::from_parts(
        &Integer::from(4_i64),
        &Integer::from(1_i64),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("area magnitude admits");
    let area = Quantity::new(area_magnitude, square_metre_id);
    let cm2 = Quantity::new(
        Rational::from_parts(
            &Integer::from(1_i64),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("cm2 magnitude admits"),
        original
            .units
            .declared_unit_id(original.keys["cm2"].clone())
            .expect("cm2 id"),
    );
    let square_centimetres = table.resolve(&cm2).expect("cm2 table unit").unit();
    let converted = filament_semantic_value::quantity::convert_quantity(
        table.resolve(&area).expect("genuine compound quantity"),
        &square_centimetres,
        &QuantityTarget::Exact,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted area conversion");
    let Outcome::Completed(converted) = converted else {
        panic!("{converted:?}")
    };
    let ConvertedValue::Exact(value) = converted.value() else {
        panic!("exact result")
    };
    let expected_cm2 = Rational::from_parts(
        &Integer::from(40_000_i64),
        &Integer::from(1_i64),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("converted magnitude admits");
    assert_eq!(value, &expected_cm2);

    let bounded_owner = support::request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits: 15,
        ..support::request_owner::test_value_limits()
    });
    let stopped = filament_semantic_value::quantity::convert_quantity(
        table
            .resolve(&area)
            .expect("same retained compound quantity"),
        square_centimetres,
        &QuantityTarget::Exact,
        &bounded_owner.bounds,
        &bounded_owner.workspace,
    )
    .expect("conversion reaches the public value bound");
    assert!(matches!(
        stopped,
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 15,
            ..
        })
    ));

    let bridge_terms = [("kg", 1_i64), ("m", 2), ("s", -2)]
        .into_iter()
        .map(|(name, power)| (original.keys[name].clone(), Integer::from(power)))
        .collect::<Vec<_>>();
    let bridge = original
        .units
        .compound_unit(&bridge_terms, &owner.bounds, &owner.workspace)
        .expect("owner compound bridge");
    let torque = original.units.unit(original.keys["N_m"].clone()).unwrap();
    let energy = original.units.unit(original.keys["J"].clone()).unwrap();
    assert_eq!(bridge.dimension(), torque.dimension());
    assert_eq!(bridge.dimension(), energy.dimension());
    let bridge_unit = QuantityUnit::Compound(bridge);
    let torque_quantity = Quantity::new(
        Rational::from_parts(
            &Integer::from(1_i64),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("torque magnitude admits"),
        original
            .units
            .declared_unit_id(original.keys["N_m"].clone())
            .unwrap(),
    );
    let energy_quantity = Quantity::new(
        Rational::from_parts(
            &Integer::from(1_i64),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("energy magnitude admits"),
        original
            .units
            .declared_unit_id(original.keys["J"].clone())
            .unwrap(),
    );
    let energy_unit = table
        .resolve(&energy_quantity)
        .expect("energy table unit")
        .unit()
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("energy unit copy");
    table
        .insert(
            bridge_unit
                .checked_copy(&owner.bounds, &owner.workspace)
                .expect("bridge unit copy"),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("insert within bounds")
        .expect("bridge unit identified");
    // Torque reaches energy only through the explicit compound bridge, one
    // conversion at a time.
    let mut current = torque_quantity;
    for target in [bridge_unit, energy_unit] {
        let result = filament_semantic_value::quantity::convert_quantity(
            table
                .resolve(&current)
                .expect("prior explicit step identity retained"),
            &target,
            &QuantityTarget::Exact,
            &owner.bounds,
            &owner.workspace,
        )
        .expect("explicit owner conversion");
        let Outcome::Completed(result) = result else {
            panic!("{result:?}")
        };
        let ConvertedValue::Exact(value) = result.value() else {
            panic!("exact bridge value")
        };
        let one = Rational::from_parts(
            &Integer::from(1_i64),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("unit conversion result admits");
        assert_eq!(value, &one);
        current = result
            .identified_quantity(
                filament_canonical::Limits::new(4096),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("identify within bounds")
            .expect("exact result identified")
            .0;
    }

    refused_source(
        "convert<Quantity<kg*m^2*s^-2>>(1 N_m)",
        "Quantity<J>",
        false,
    );
}
