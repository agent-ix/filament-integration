// SPDX-License-Identifier: AGPL-3.0-or-later
//! TC-113: source/native selected-model quantity subcells; generated remains Planned.
#[path = "support/tc187_p8_model_values.rs"]
mod model;
mod support;

use ix_trace_rs::trace;

use std::collections::BTreeMap;

use filament_checked::{model::function::FormedUnits, node::CheckedNode};
use filament_eval::FamilyOutcome;
use filament_exact::{
    ComparisonOperator, IllTyped, IllTypedCause, Integer, Outcome, Quantity, Rational, Value,
    ValueLimits,
};
use filament_semantic_value::{
    checking::CheckingLimits,
    quantity::{
        QuantityOperation, QuantityRefusal, QuantityTarget, QuantityUnit, UnitScope,
        compare_quantity, convert_quantity, evaluate_quantity_unit,
    },
};
use fsl_package::CheckedPackage;
use fsl_package::wire_id::structural_id;
use fsl_semantics::check::{
    AssemblyCause, CheckCause, EquivalenceClasses, EquivalenceFault, EquivalenceRetained,
    PackageDeclarations,
};

fn exact(n: i64) -> Rational {
    let owner = support::request_owner::RequestOwner::new();
    Rational::from_parts(
        &Integer::from(n),
        &Integer::one(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("the test rational fits the shared owner limits")
}
fn reciprocal(value: &Rational) -> Rational {
    let owner = support::request_owner::RequestOwner::new();
    Rational::from_parts(
        value.denominator(),
        value.numerator(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("positive reciprocal fits the request bounds")
}
fn limits() -> ValueLimits {
    support::request_owner::test_value_limits()
}
fn integer_text(value: &Integer, owner: &support::request_owner::RequestOwner) -> String {
    value
        .to_decimal_text(&owner.bounds, &owner.workspace)
        .expect("exact integer spelling admits")
        .as_str()
        .to_owned()
}
fn mismatch(body: &str, clock: bool, selected: &str) {
    let source = model::source(body, clock);
    let package = model::assemble(&source, false).expect("original quantity declarations assemble");
    let regions = package.regions();
    let refusals = package
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect_err("original typed refusal");
    let [refusal] = refusals.as_slice() else {
        panic!("one original refusal: {refusals:?}");
    };
    assert!(matches!(
        refusal.cause.as_ref(),
        CheckCause::IllTyped(IllTypedCause::TypeMismatch)
    ));
    assert_eq!(
        refusal.cause.catalog_code().map(|code| code.to_string()),
        Some("ill_typed/type-mismatch".to_owned())
    );
    let region = regions.region(&refusal.location).expect("original region");
    assert_eq!(
        &source[usize::try_from(region.start()).expect("source start")
            ..usize::try_from(region.end()).expect("source end")],
        selected
    );
}
fn native_units() -> PackageDeclarations {
    model::assemble(
        &model::source(
            "dimension Dur = R::Time; unit dsec : Dur = rational(1, 1);",
            false,
        ),
        false,
    )
    .expect("original native units")
}
fn original_local<'a>(
    package: &'a PackageDeclarations,
    source: &str,
    name: &str,
) -> &'a filament_semantic_value::unit::Unit {
    let keys: Vec<_> = package
        .nominal_spans
        .iter()
        .filter(|(_, span)| &source[span.start..span.end] == name)
        .map(|(key, _)| key.clone())
        .collect();
    let [key] = keys.as_slice() else {
        panic!("one original {name}: {keys:?}");
    };
    package.units.unit(key.clone()).expect("actual local unit")
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-21")]
#[test]
fn u36_calls_and_incompatible_operations_keep_original_source_loci() {
    model::bind(
        "U36",
        &[
            "f(3 R::s)",
            "f(3 F::s)",
            "f(3 s)",
            "3 R::s + 3 F::s",
            "3 R::s < 3 F::s",
            "convert<Quantity<F::s>>(3 R::s)",
            "convert<Quantity<dsec>>(3 R::s)",
        ],
        &[
            "the first call is admitted",
            "type-mismatch",
            "with no charge",
            "direct conversion to `dsec` refuses",
        ],
    );
    const F: &str = "function f using v(d: Quantity<R::s>): Boolean pure { true }";
    let package = model::checked(
        &format!("{F} function observe using v(): Boolean pure {{ f(3 R::s) }}"),
        false,
    );
    assert_eq!(
        package
            .checker_record()
            .checked()
            .functions()
            .function_state(1)
            .expect("actual call function")
            .name(),
        "observe"
    );
    for arg in ["3 F::s", "3 s"] {
        mismatch(
            &format!("{F} function observe using v(): Boolean pure {{ f({arg}) }}"),
            false,
            arg,
        );
    }
    for expr in [
        "3 R::s + 3 F::s",
        "3 R::s < 3 F::s",
        "convert<Quantity<F::s>>(3 R::s)",
    ] {
        let return_type = if expr.contains('<') && !expr.starts_with("convert") {
            "Boolean"
        } else {
            "Quantity<R::s>"
        };
        mismatch(
            &format!("function observe using v(): {return_type} pure {{ {expr} }}"),
            false,
            expr,
        );
    }
    mismatch(
        "dimension Dur = R::Time; unit dsec : Dur = rational(1, 1); function observe using v(): Quantity<dsec> pure { convert<Quantity<dsec>>(3 R::s) }",
        false,
        "convert<Quantity<dsec>>(3 R::s)",
    );
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-21")]
#[test]
fn u36_native_incompatibility_preserves_typed_refusals() {
    model::bind(
        "U36",
        &[
            "3 R::s + 3 F::s",
            "3 R::s < 3 F::s",
            "convert<Quantity<F::s>>(3 R::s)",
            "convert<Quantity<dsec>>(3 R::s)",
        ],
        &[
            "incompatible dimensions with no charge",
            "direct conversion to `dsec` refuses",
        ],
    );
    let package = native_units();
    let r = model::imported_unit(&package, "acme/rpc", "s");
    let f = model::imported_unit(&package, "acme/flow", "s");
    assert_ne!(r.dimension_node(), f.dimension_node());
    let source = model::source(
        "dimension Dur = R::Time; unit dsec : Dur = rational(1, 1);",
        false,
    );
    let d = original_local(&package, &source, "dsec");
    assert_ne!(r.dimension_node(), d.dimension_node());
    assert_eq!(r.dimension(), d.dimension());
    let context = model::checked(
        "dimension Dur = R::Time; unit dsec : Dur = rational(1, 1);",
        false,
    );
    let table = context.checker_record().scope().types().units();
    let rq = Quantity::new(exact(3), r.id());
    let fq = Quantity::new(exact(3), f.id());
    let owner = support::request_owner::RequestOwner::new();
    let ill = IllTyped {
        cause: IllTypedCause::IncompatibleDimensions,
    };
    assert_eq!(
        evaluate_quantity_unit(
            QuantityOperation::Add(
                table.resolve(&rq).expect("R"),
                table.resolve(&fq).expect("F")
            ),
            filament_canonical::Limits::new(owner.workspace.bound()),
            &owner.bounds,
            &owner.workspace,
        ),
        Err(QuantityRefusal::IllTyped(ill))
    );
    assert_eq!(
        compare_quantity(
            ComparisonOperator::Less,
            table.resolve(&rq).expect("R"),
            table.resolve(&fq).expect("F"),
            &owner.bounds,
            &owner.workspace
        ),
        Err(ill)
    );
    for target in [f.id(), d.id()] {
        assert_eq!(
            convert_quantity(
                table.resolve(&rq).expect("R"),
                table.get(target).expect("target"),
                &QuantityTarget::Exact,
                &owner.bounds,
                &owner.workspace
            ),
            Err(ill)
        );
    }
}

fn selected(package: &CheckedPackage, whole: bool) -> (CheckedNode<'_>, usize, &FormedUnits) {
    let function = package
        .checker_record()
        .checked()
        .functions()
        .function_state(0)
        .expect("original observe");
    assert_eq!(function.name(), "observe");
    if whole {
        (function.body(), function.slots(), function.formed_units())
    } else {
        let children = function.body().children();
        let [left, _] = children.as_slice() else {
            panic!("original Boolean equality wrapper");
        };
        (*left, function.slots(), function.formed_units())
    }
}

fn agree(package: &CheckedPackage, whole: bool, native: &Outcome<Quantity>) {
    let (node, slots, formed_units) = selected(package, whole);
    let owner = support::request_owner::RequestOwner::new();
    let mut context = owner.eval_context();
    let evaluation = fsl_eval::value::evaluate_closed_with_frame(
        package,
        node,
        slots,
        Vec::new(),
        formed_units,
        &mut context,
    )
    .expect("original closed FSL stage");
    let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
        panic!("original value stage");
    };
    assert!(evaluation.location.is_none());
    assert!(evaluation.losses.is_empty());
    let actual = match native {
        Outcome::Completed(value) => Outcome::Completed(Value::Quantity(
            value
                .checked_copy(&owner.bounds, &owner.workspace)
                .expect("typed quantity copy admits"),
        )),
        Outcome::Stopped(reason) => Outcome::Stopped(reason.clone()),
    };
    let Outcome::Completed(Value::Quantity(quantity)) = &outcome else {
        panic!("original stage must complete with a quantity: {outcome:?}");
    };
    assert_eq!(
        native,
        &Outcome::Completed(
            quantity
                .checked_copy(&owner.bounds, &owner.workspace)
                .expect("typed quantity copy admits")
        ),
        "entire typed quantity outcome"
    );
    assert_eq!(
        format!("{outcome:?}"),
        format!("{actual:?}"),
        "typed source/native value outcome"
    );
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-21")]
#[test]
fn u36_quotients_and_products_preserve_native_canonical_maps_and_values() {
    model::bind(
        "U36",
        &[
            "3 R::s / 3 F::s",
            "3 R::s / 3 R::s",
            "(3 R::s) * (2 F::s)",
            "(3 R::s) * (2 R::s)",
        ],
        &[
            "is not dimensionless",
            "second is dimensionless",
            "unequal compound units",
        ],
    );
    let original = native_units();
    let r = model::imported_unit(&original, "acme/rpc", "s");
    let f = model::imported_unit(&original, "acme/flow", "s");
    let mut products = Vec::new();
    for (expr, divide, other, expected, dimension_terms, unit_terms) in [
        (
            "3 R::s / 3 F::s",
            true,
            &f,
            1,
            vec![(r.dimension_node(), 1), (f.dimension_node(), -1)],
            vec![(r.root(), 1), (f.root(), -1)],
        ),
        ("3 R::s / 3 R::s", true, &r, 1, vec![], vec![]),
        (
            "(3 R::s) * (2 F::s)",
            false,
            &f,
            6,
            vec![(r.dimension_node(), 1), (f.dimension_node(), 1)],
            vec![(r.root(), 1), (f.root(), 1)],
        ),
        (
            "(3 R::s) * (2 R::s)",
            false,
            &r,
            6,
            vec![(r.dimension_node(), 2)],
            vec![(r.root(), 2)],
        ),
    ] {
        let package = model::checked(
            &format!("function observe using v(): Boolean pure {{ ({expr}) = ({expr}) }}"),
            false,
        );
        let table = package.checker_record().scope().types().units();
        let left = Quantity::new(exact(3), r.id());
        let right = Quantity::new(exact(if divide { 3 } else { 2 }), other.id());
        let a = table.resolve(&left).expect("actual R operand");
        let b = table.resolve(&right).expect("actual selected operand");
        let operation = if divide {
            QuantityOperation::Divide(a, b)
        } else {
            QuantityOperation::Multiply(a, b)
        };
        let owner = support::request_owner::RequestOwner::new();
        let Outcome::Completed((quantity, unit)) = evaluate_quantity_unit(
            operation,
            filament_canonical::Limits::new(owner.workspace.bound()),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("native original operation") else {
            panic!("complete original quantity");
        };
        assert_eq!(quantity.magnitude(), &exact(expected));
        assert_eq!(quantity.unit(), &unit.id());
        let QuantityUnit::Compound(compound) = unit.unit() else {
            panic!("canonical compound");
        };
        let expected_dimensions: BTreeMap<_, String> = dimension_terms
            .into_iter()
            .map(|(key, exponent)| (key, exponent.to_string()))
            .collect();
        let expected_units: BTreeMap<_, String> = unit_terms
            .into_iter()
            .map(|(key, exponent)| (key, exponent.to_string()))
            .collect();
        assert_eq!(
            compound
                .dimension()
                .exponents()
                .map(|(key, n)| (key.clone(), integer_text(n, &owner)))
                .collect::<BTreeMap<_, _>>(),
            expected_dimensions
        );
        assert_eq!(
            compound
                .terms()
                .map(|(key, n)| (key.clone(), integer_text(n, &owner)))
                .collect::<BTreeMap<_, _>>(),
            expected_units
        );
        agree(&package, false, &Outcome::Completed(quantity));
        if !divide {
            products.push(unit);
        }
    }
    assert_eq!(products.len(), 2);
    assert_ne!(
        products[0], products[1],
        "equal magnitudes do not identify different model roots"
    );
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-21")]
#[test]
fn u36_original_whole_let_bridges_compound_to_dur_with_native_identity() {
    model::bind(
        "U36",
        &["let c = ((3 R::s) * (1 R::s)) / (1 R::s) in convert<Quantity<dsec>>(c)"],
        &[
            "binding `c` is `3`",
            "one term `R::s` at exponent 1",
            "3 dsec",
        ],
    );
    let declarations = "dimension Dur = R::Time; unit dsec : Dur = rational(1, 1);";
    let package = model::checked(
        &format!(
            "{declarations} function observe using v(): Quantity<dsec> pure {{ let c = ((3 R::s) * (1 R::s)) / (1 R::s) in convert<Quantity<dsec>>(c) }}"
        ),
        false,
    );
    let source = model::source(declarations, false);
    let original = model::assemble(&source, false).expect("original owner unit acquisition");
    let r = model::imported_unit(&original, "acme/rpc", "s");
    let d = original_local(&original, &source, "dsec");
    let table = package.checker_record().scope().types().units();
    let mut scope = UnitScope::new(table);
    let three = Quantity::new(exact(3), r.id());
    let one = Quantity::new(exact(1), r.id());
    let owner = support::request_owner::RequestOwner::new();
    let Outcome::Completed((product, product_unit)) = evaluate_quantity_unit(
        QuantityOperation::Multiply(
            scope.resolve(&three).expect("R three"),
            scope.resolve(&one).expect("R one"),
        ),
        filament_canonical::Limits::new(owner.workspace.bound()),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("native product") else {
        panic!("product must complete before quotient");
    };
    scope
        .form(product_unit, &owner.bounds, &owner.workspace)
        .expect("form product unit");
    let Outcome::Completed((bound, bound_unit)) = evaluate_quantity_unit(
        QuantityOperation::Divide(
            scope.resolve(&product).expect("actual formed product"),
            scope.resolve(&one).expect("R one"),
        ),
        filament_canonical::Limits::new(owner.workspace.bound()),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("native quotient") else {
        panic!("quotient must complete before conversion");
    };
    assert_eq!(bound.magnitude(), &exact(3));
    let QuantityUnit::Compound(compound) = bound_unit.unit() else {
        panic!("let binding compound unit");
    };
    assert_eq!(
        compound
            .terms()
            .map(|(key, n)| (key.clone(), integer_text(n, &owner)))
            .collect::<Vec<_>>(),
        [(r.root(), "1".to_owned())]
    );
    assert_eq!(
        compound
            .dimension()
            .exponents()
            .map(|(key, n)| (key.clone(), integer_text(n, &owner)))
            .collect::<Vec<_>>(),
        [(r.dimension_node(), "1".to_owned())]
    );
    scope
        .form(bound_unit, &owner.bounds, &owner.workspace)
        .expect("form bound unit");
    let converted = convert_quantity(
        scope.resolve(&bound).expect("actual formed binding"),
        scope.get(d.id()).expect("actual Dur unit"),
        &QuantityTarget::Exact,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("compound meets Dur map");
    let Outcome::Completed(converted) = converted else {
        panic!("bridge must complete");
    };
    let (result, unit) = converted
        .identified_quantity(
            filament_canonical::Limits::new(owner.workspace.bound()),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("exact original native conversion handoff")
        .expect("conversion has an identified quantity");
    assert_eq!(result, Quantity::new(exact(3), d.id()));
    assert_eq!(unit.unit(), scope.get(d.id()).expect("original Dur target"));
    agree(&package, true, &Outcome::Completed(result));
}

fn span(source: &str, text: &str) -> fsl_foundation::Span {
    let starts: Vec<_> = source.match_indices(text).map(|(index, _)| index).collect();
    let [start] = starts.as_slice() else {
        panic!("one original {text}: {starts:?}");
    };
    fsl_foundation::Span {
        start: *start,
        end: start + text.len(),
    }
}
fn dimension(package: &PackageDeclarations, source: &str, alias: &str) -> filament_exact::NodeKey {
    match alias {
        "R::Time" => model::imported_unit(package, "acme/rpc", "s").dimension_node(),
        "F::Time" => model::imported_unit(package, "acme/flow", "s").dimension_node(),
        "G::Time" => model::imported_unit(package, "acme/clock", "ms").dimension_node(),
        "Time" => original_local(package, source, "s").dimension_node(),
        _ => panic!("unselected dimension {alias}"),
    }
}
fn admitted_equivalences(body: &str, clock: bool, pairs: &[(&str, [&str; 2], Rational)]) {
    let source = model::source(body, clock);
    let original = model::assemble(&source, false).expect("original equivalence admission");
    assert_eq!(original.dimension_equivalences.len(), pairs.len());
    let owner = support::request_owner::RequestOwner::new();
    let classes = EquivalenceClasses::new(
        &original.dimension_equivalences,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original equivalence classes");
    for (row, (text, names, ratio)) in original.dimension_equivalences.iter().zip(pairs) {
        assert_eq!(row.span, span(&source, text));
        let mut keys = names.map(|name| dimension(&original, &source, name));
        let expected_scale = if keys[0] < keys[1] {
            ratio
                .checked_copy(&owner.bounds, &owner.workspace)
                .expect("expected equivalence scale copy admits")
        } else {
            keys.swap(0, 1);
            reciprocal(ratio)
        };
        assert_eq!(row.dimensions, keys);
        assert_eq!(&*row.root_scale, &expected_scale);
        let (root, _) = classes
            .class(
                dimension(&original, &source, names[0]),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("first equivalence class");
        let (other, _) = classes
            .class(
                dimension(&original, &source, names[1]),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("second equivalence class");
        assert_eq!(root, other);
        let id = serde_json::to_value(structural_id(&row.key)).expect("actual row owner");
        assert_eq!(id["package"], "agent-ix/tc113-model-values");
        assert_eq!(id["path"][0], "scalar_type");
        assert_eq!(id["path"][1], "dimension_equivalence");
    }
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-23", "FSpec-FR-142-AC-26")]
#[test]
fn u38_u40_original_ratio_spellings_and_three_root_classes_admit() {
    model::bind(
        "U38",
        &["1 R::s = 1000 F::ms", "Time ~ F::Time by 1 s = 1 F::s"],
        &["with three roots"],
    );
    model::bind(
        "U40",
        &[
            "1 R::s = 1000 G::ms",
            "1 R::s = 1 G::s",
            "1000 G::ms = 1 R::s",
            "1 F::s = 1000 G::ms",
        ],
        &[
            "three spellings are admitted",
            "root ratio, 1000",
            "declaration is admitted",
        ],
    );
    admitted_equivalences(
        model::RF,
        false,
        &[(model::RF, ["R::Time", "F::Time"], exact(1))],
    );
    let local = "dimension Time ~ F::Time by 1 s = 1 F::s;";
    admitted_equivalences(
        &format!("{} {local}", model::RF),
        false,
        &[
            (model::RF, ["R::Time", "F::Time"], exact(1)),
            (local, ["Time", "F::Time"], exact(1)),
        ],
    );
    for (text, names, ratio) in [
        (model::RG, ["R::Time", "G::Time"], exact(1000)),
        (
            "dimension R::Time ~ G::Time by 1 R::s = 1 G::s;",
            ["R::Time", "G::Time"],
            exact(1000),
        ),
        (
            "dimension G::Time ~ R::Time by 1000 G::ms = 1 R::s;",
            ["G::Time", "R::Time"],
            reciprocal(&exact(1000)),
        ),
    ] {
        admitted_equivalences(text, true, &[(text, names, ratio)]);
    }
    let fg = "dimension F::Time ~ G::Time by 1 F::s = 1000 G::ms;";
    admitted_equivalences(
        &format!("{} {} {fg}", model::RG, model::RF),
        true,
        &[
            (model::RG, ["R::Time", "G::Time"], exact(1000)),
            (model::RF, ["R::Time", "F::Time"], exact(1)),
            (fg, ["F::Time", "G::Time"], exact(1000)),
        ],
    );
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-26")]
#[test]
fn u40_conflicting_cycle_retains_every_original_declaration_in_order() {
    model::bind(
        "U40",
        &["1 F::s = 1001 G::ms"],
        &[
            "conflicting-definition",
            "retaining the three declarations in source order",
        ],
    );
    let bad = "dimension F::Time ~ G::Time by 1 F::s = 1001 G::ms;";
    let source = model::source(&format!("{} {} {bad}", model::RG, model::RF), true);
    let refusal = model::assemble(&source, false).expect_err("original closing ratio conflicts");
    let [error] = refusal.errors() else {
        panic!("one cycle refusal: {refusal:?}");
    };
    assert_eq!(
        error.cause,
        AssemblyCause::DimensionEquivalence {
            fault: EquivalenceFault::Conflicting,
            retained: [
                (model::RG, ["R::Time", "G::Time"]),
                (model::RF, ["R::Time", "F::Time"]),
                (bad, ["F::Time", "G::Time"])
            ]
            .into_iter()
            .map(|(text, names)| EquivalenceRetained::Declaration {
                dimensions: names.map(str::to_owned),
                span: span(&source, text)
            })
            .collect()
        }
    );
    assert_eq!(error.span, span(&source, bad));
    assert_eq!(
        error.cause.catalog_code().to_string(),
        "invalid_package/conflicting-definition"
    );
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-24")]
#[test]
fn u38_missing_mass_unit_and_unanchored_force_keep_original_named_causes() {
    model::bind(
        "U38",
        &["1 R::kg = 1 F::kg", "Force = F::Mass"],
        &["at `F::kg`", "ix://acme/flow/dimension/Mass", "and `n`"],
    );
    for (body, missing) in [
        ("dimension R::Mass ~ F::Mass by 1 R::kg = 1 F::kg;", true),
        (
            "dimension Force = F::Mass; unit n : Force = rational(1, 1);",
            false,
        ),
    ] {
        let source = model::source(body, false);
        let refusal = model::assemble(&source, true).expect_err("original mass use refuses");
        let [error] = refusal.errors() else {
            panic!("one first mass refusal: {refusal:?}");
        };
        assert_eq!(
            error.cause.catalog_code().to_string(),
            "missing_declaration/missing-name"
        );
        if missing {
            assert_eq!(
                error.cause,
                AssemblyCause::UnresolvedQuantityName {
                    name: "F::kg".to_owned()
                }
            );
            assert_eq!(error.span, span(&source, "F::kg"));
        } else {
            assert_eq!(
                error.cause,
                AssemblyCause::UnanchoredBaseDimension {
                    dimension: "ix://acme/flow/dimension/Mass".to_owned(),
                    unit: "n".to_owned()
                }
            );
            assert_eq!(
                &source[error.span.start..error.span.end],
                "model F = \"acme/flow\";"
            );
        }
    }
}

const TORQUE: &str = "dimension Length; unit m : Length = rational(1, 1); dimension Mass; unit kg : Mass = rational(1, 1); dimension Torque = Length ^ 2 * Mass / Time ^ 2; dimension Energy = Length ^ 2 * Mass / Time ^ 2; unit N_m : Torque = rational(1, 1); unit J : Energy = rational(1, 1);";
const TE: &str = "dimension Torque ~ Energy by 1 N_m = 1 J;";

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-24")]
#[test]
fn u38_derived_equivalence_admission_and_invalid_ratio_keep_original_dimensions() {
    model::bind(
        "U38",
        &["Torque ~ Energy by 1 N_m = 1 J", "by 1 N_m = 2 J"],
        &["converts exactly with it", "incompatible-definition"],
    );
    let source = model::source(&format!("{TORQUE} {TE}"), false);
    let package = model::assemble(&source, false).expect("original derived equivalence admits");
    let torque = original_local(&package, &source, "N_m");
    let energy = original_local(&package, &source, "J");
    assert_ne!(torque.dimension_node(), energy.dimension_node());
    assert_eq!(torque.dimension(), energy.dimension());
    let [row] = package.dimension_equivalences.as_slice() else {
        panic!("one original Torque/Energy relation");
    };
    assert_eq!(row.span, span(&source, TE));
    assert_eq!(&*row.root_scale, &exact(1));
    let mut pair = [torque.dimension_node(), energy.dimension_node()];
    pair.sort();
    assert_eq!(row.dimensions, pair);
    let owner = support::request_owner::RequestOwner::new();
    let classes = EquivalenceClasses::new(
        &package.dimension_equivalences,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original equivalence classes");
    let (torque_root, _) = classes
        .class(torque.dimension_node(), &owner.bounds, &owner.workspace)
        .expect("Torque class");
    let (energy_root, _) = classes
        .class(energy.dimension_node(), &owner.bounds, &owner.workspace)
        .expect("Energy class");
    assert_eq!(torque_root, energy_root);
    let bad = "dimension Torque ~ Energy by 1 N_m = 2 J;";
    let source = model::source(&format!("{TORQUE} {bad}"), false);
    let refusal = model::assemble(&source, false).expect_err("incompatible derived root ratio");
    let [error] = refusal.errors() else {
        panic!("one derived ratio refusal: {refusal:?}");
    };
    assert_eq!(error.span, span(&source, bad));
    assert_eq!(
        error.cause,
        AssemblyCause::DimensionEquivalence {
            fault: EquivalenceFault::Incompatible,
            retained: vec![
                EquivalenceRetained::Dimension {
                    name: "Torque".to_owned(),
                    key: Some(torque.dimension_node())
                },
                EquivalenceRetained::Dimension {
                    name: "Energy".to_owned(),
                    key: Some(energy.dimension_node())
                }
            ]
        }
    );
    assert_eq!(
        error.cause.catalog_code().to_string(),
        "invalid_package/incompatible-definition"
    );
    mismatch(
        &format!(
            "{TORQUE} function observe using v(): Quantity<J> pure {{ convert<Quantity<J>>(1 N_m) }}"
        ),
        false,
        "convert<Quantity<J>>(1 N_m)",
    );
    let context = model::checked(TORQUE, false);
    let table = context.checker_record().scope().types().units();
    let quantity = Quantity::new(exact(1), torque.id());
    let owner = support::request_owner::RequestOwner::new();
    assert_eq!(
        convert_quantity(
            table.resolve(&quantity).expect("original torque"),
            table.get(energy.id()).expect("original energy"),
            &QuantityTarget::Exact,
            &owner.bounds,
            &owner.workspace
        ),
        Err(IllTyped {
            cause: IllTypedCause::IncompatibleDimensions
        })
    );
}

#[trace("TC-113", "FSpec-TC-187", "FSpec-FR-142-AC-23", "FSpec-FR-142-AC-26")]
#[test]
fn u38_u40_unconverted_source_operations_and_unrelated_conversion_refuse() {
    model::bind(
        "U38",
        &[
            "3 R::s + 3 F::s",
            "3 R::s = 3 F::s",
            "f(3 F::s)",
            "convert<Quantity<R::m>>(3 F::s)",
        ],
        &["distinct units", "at the argument", "unrelated dimensions"],
    );
    model::bind("U40", &["3 R::s + 3 G::ms"], &["distinct units"]);
    for (eq, clock, other) in [(model::RF, false, "F::s"), (model::RG, true, "G::ms")] {
        let sum = format!("3 R::s + 3 {other}");
        mismatch(
            &format!("{eq} function observe using v(): Quantity<R::s> pure {{ {sum} }}"),
            clock,
            &sum,
        );
    }
    mismatch(
        &format!(
            "{} function observe using v(): Boolean pure {{ 3 R::s = 3 F::s }}",
            model::RF
        ),
        false,
        "3 R::s = 3 F::s",
    );
    mismatch(
        &format!(
            "{} function f using v(d: Quantity<R::s>): Boolean pure {{ true }} function observe using v(): Boolean pure {{ f(3 F::s) }}",
            model::RF
        ),
        false,
        "3 F::s",
    );
    mismatch(
        &format!(
            "{} function observe using v(): Quantity<R::m> pure {{ convert<Quantity<R::m>>(3 F::s) }}",
            model::RF
        ),
        false,
        "convert<Quantity<R::m>>(3 F::s)",
    );
    let original =
        model::assemble(&model::source(model::RF, false), false).expect("original Time relation");
    let f = model::imported_unit(&original, "acme/flow", "s");
    let m = model::imported_unit(&original, "acme/rpc", "m");
    let context = model::checked(model::RF, false);
    let table = context.checker_record().scope().types().units();
    let quantity = Quantity::new(exact(3), f.id());
    let owner = support::request_owner::RequestOwner::new();
    assert_eq!(
        convert_quantity(
            table.resolve(&quantity).expect("original flow"),
            table.get(m.id()).expect("unrelated original Length"),
            &QuantityTarget::Exact,
            &owner.bounds,
            &owner.workspace
        ),
        Err(IllTyped {
            cause: IllTypedCause::IncompatibleDimensions
        })
    );
}

fn characterize_missing_equivalent_conversion(
    id: &str,
    equivalence: &str,
    owner: &str,
    unit: &str,
    expected: &str,
    ratio: i64,
    clock: bool,
) {
    let expression = format!(
        "convert<Quantity<{}::{}>>(3 R::s)",
        if clock { "G" } else { "F" },
        unit
    );
    model::bind(id, &[&expression], &[expected]);
    // This is a measured disagreement with the positive vector, not its acceptance test.
    let body = format!(
        "{equivalence} function observe using v(): Quantity<{}::{}> pure {{ {expression} }}",
        if clock { "G" } else { "F" },
        unit
    );
    let source = model::source(&body, clock);
    mismatch(&body, clock, &expression);
    let original = model::assemble(&source, false).expect("genuine relation admission");
    let r = model::imported_unit(&original, "acme/rpc", "s");
    let target = model::imported_unit(&original, owner, unit);
    let owner = support::request_owner::RequestOwner::new();
    let classes = EquivalenceClasses::new(
        &original.dimension_equivalences,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original equivalence classes");
    let (root, _) = classes
        .class(r.dimension_node(), &owner.bounds, &owner.workspace)
        .expect("original source class");
    let (target_root, _) = classes
        .class(target.dimension_node(), &owner.bounds, &owner.workspace)
        .expect("original target class");
    assert_eq!(root, target_root);
    assert_ne!(r.dimension_node(), target.dimension_node());
    let [row] = original.dimension_equivalences.as_slice() else {
        panic!("one original equivalence row");
    };
    let expected_scale = if row.dimensions[0] == r.dimension_node() {
        exact(ratio)
    } else {
        reciprocal(&exact(ratio))
    };
    assert_eq!(&*row.root_scale, &expected_scale);
    let context = model::checked(equivalence, clock);
    let table = context.checker_record().scope().types().units();
    assert_eq!(
        matches!(table.get(r.id()), Some(QuantityUnit::Declared(unit)) if unit.id() == r.id()),
        true
    );
    assert_eq!(
        matches!(table.get(target.id()), Some(QuantityUnit::Declared(unit)) if unit.id() == target.id()),
        true
    );
    let quantity = Quantity::new(exact(3), r.id());
    let owner = support::request_owner::RequestOwner::new();
    let result = convert_quantity(
        table
            .resolve(&quantity)
            .expect("actual original context source"),
        table
            .get(target.id())
            .expect("actual original context target"),
        &QuantityTarget::Exact,
        &owner.bounds,
        &owner.workspace,
    );
    assert_eq!(
        result,
        Err(IllTyped {
            cause: IllTypedCause::IncompatibleDimensions
        })
    );
    assert_eq!(
        result,
        Err(IllTyped {
            cause: IllTypedCause::IncompatibleDimensions
        })
    );
}

#[trace("TC-113", "FSpec-TC-187")]
#[test]
fn characterize_u38_checked_and_native_conversion_missing_equivalence_effect() {
    characterize_missing_equivalent_conversion(
        "U38",
        model::RF,
        "acme/flow",
        "s",
        "3 F::s",
        1,
        false,
    );
}

#[trace("TC-113", "FSpec-TC-187")]
#[test]
fn characterize_u40_checked_and_native_conversion_missing_equivalence_effect() {
    characterize_missing_equivalent_conversion(
        "U40",
        model::RG,
        "acme/clock",
        "ms",
        "3000 G::ms",
        1000,
        true,
    );
}
