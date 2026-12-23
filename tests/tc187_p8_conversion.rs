// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original checked quantity operations and independently admitted native inputs.

use filament_eval::FamilyOutcome;
use filament_exact::{Integer, LimitKind, Outcome, Quantity, Rational, Value, ValueLimits};
use filament_semantic_value::quantity::{QuantityTarget, convert_quantity};
use filament_specification::{TestCase, vectors_of};
use fsl_replay::{
    AdmittedContext, AdmittedUnit, CompileRequest, CompileUnit, DependencyInput, ReplayLimits,
    StageLimits,
};
use ix_trace_rs::trace;

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;

const HEADER: &str =
    "language \"ix:native\" edition \"1-draft\"; profile v = \"filament.value.complete/v1\";";
const LENGTH: &str = "dimension L; unit m : L = rational(1, 1); unit cm : L = rational(1, 100) * m; unit metre_alias : L = rational(1, 1) * m;";
const TEMPERATURE: &str = "dimension Theta; unit K : Theta = rational(1, 1); unit degC : Theta = rational(1, 1) * K + rational(5463, 20); unit degF : Theta = rational(5, 9) * K + rational(45967, 180);";

fn bind(id: &str, input: &str, expected: &str) {
    let rows = vectors_of(TestCase::Tc187)
        .filter(|row| row.id == id)
        .collect::<Vec<_>>();
    let [row] = rows.as_slice() else {
        panic!("one public vector {id}");
    };
    assert_eq!(row.inputs, input, "{id} entire input cell");
    assert_eq!(row.expected, expected, "{id} entire expected cell");
}

fn rational(n: i64, d: i64) -> Rational {
    let owner = support::request_owner::RequestOwner::new();
    Rational::from_parts(
        &Integer::from(n),
        &Integer::from(d),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("nonzero denominator")
}

fn admitted(source: &str) -> AdmittedContext {
    let owner = support::request_owner::RequestOwner::new();
    fsl_replay::compile_admitted(
        CompileRequest::new(
            CompileUnit {
                source: fsl_foundation::SourceIdentity::new("agent-ix", "scalar-operations"),
                package_name: "agent-ix/scalar-operations".to_owned(),
                path: "scalar-operations.native",
                bytes: source.as_bytes(),
            },
            &fsl_model_intake::ModelPackageInput::new(),
            &DependencyInput::default(),
            StageLimits::default(),
            ReplayLimits::default(),
        ),
        &owner.fsl_exec(),
    )
    .expect("identical original source admits")
    .into_parts()
    .1
}

fn unit<'a>(context: &'a AdmittedContext, name: &str) -> &'a AdmittedUnit {
    let owner = support::request_owner::RequestOwner::new();
    let name = fsl_replay::Identifier::construct(name.to_owned(), &owner.bounds, &owner.workspace)
        .expect("authored unit name");
    let matches = context
        .units()
        .filter(|unit| unit.qualified_name().iter().eq([&name]))
        .collect::<Vec<_>>();
    let [unit] = matches.as_slice() else {
        panic!("one original declared unit {:?}", name.as_str());
    };
    unit
}

fn limits() -> ValueLimits {
    support::request_owner::test_value_limits()
}

fn lift<T>(outcome: Outcome<T>, completed: impl FnOnce(T) -> Value) -> Outcome<Value> {
    match outcome {
        Outcome::Completed(value) => Outcome::Completed(completed(value)),
        Outcome::Stopped(stop) => Outcome::Stopped(stop),
    }
}

/// Compare two outcomes by their quantities or stops. `Debug` for `Value` prints only the kind.
fn assert_same_outcome(source: &Outcome<Value>, native: &Outcome<Value>, what: &str) {
    match (source, native) {
        (
            Outcome::Completed(Value::Quantity(source)),
            Outcome::Completed(Value::Quantity(native)),
        ) => assert_eq!(source, native, "{what}"),
        (Outcome::Stopped(source), Outcome::Stopped(native)) => {
            assert_eq!(source, native, "{what}")
        }
        _ => panic!("{what}: {source:?} / {native:?}"),
    }
}

fn conversion(
    declarations: &str,
    source_unit: &str,
    target: &str,
    n: i64,
    limits: ValueLimits,
) -> (Outcome<Value>, AdmittedContext) {
    let source = format!(
        "{HEADER} {declarations} function observe using v(): Quantity<{target}> pure {{ convert<Quantity<{target}>>({n} {source_unit}) }}"
    );
    let checked = family_checked_source::checked(&source);
    let package = checked.package();
    let context = admitted(&source);
    let name = "observe";
    let function = package
        .checker_record()
        .checked()
        .functions()
        .function_by_identity(
            &package
                .checker_record()
                .function_identity(name)
                .expect("authored observe identity"),
        )
        .expect("original checked body");
    let owner = support::request_owner::RequestOwner::with_limits(limits);
    let mut source_context = owner.eval_context();
    let evaluated = fsl_eval::value::evaluate_closed_with_frame(
        package,
        function.body(),
        function.slots(),
        Vec::new(),
        function.formed_units(),
        &mut source_context,
    )
    .expect("actual closed conversion evaluates");
    let FamilyOutcome::Evaluated(source_outcome) = evaluated.outcome else {
        panic!("quantity family: {:?}", evaluated.outcome);
    };
    assert!(
        evaluated.losses.is_empty(),
        "exact conversion has no loss: {:?}",
        evaluated.losses
    );
    match &source_outcome {
        Outcome::Completed(_) => assert!(evaluated.location.is_none()),
        // Value ceilings are per value: an over-wide literal stops where it is
        // loaded, before the conversion node above it.
        Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            ..
        }) => {
            assert_eq!(
                evaluated.location,
                Some(function.body().children()[0].location().clone())
            )
        }
        Outcome::Stopped(_) => {
            assert_eq!(evaluated.location, Some(function.body().location().clone()))
        }
    }
    let quantity = Quantity::new(rational(n, 1), unit(&context, source_unit).id());
    assert_ne!(
        quantity.unit(),
        &unit(&context, target).id(),
        "original source/target identities stay distinct"
    );
    let mut owner = support::request_owner::RequestOwner::with_limits(limits);
    let native = convert_quantity(
        context
            .unit_table()
            .resolve(&quantity)
            .expect("real admitted source unit"),
        unit(&context, target).quantity_unit(),
        &QuantityTarget::Exact,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("same admitted dimension");
    let native_outcome = lift(native, |conversion| {
        let (quantity, identified) = conversion
            .identified_quantity(
                filament_canonical::Limits::new(owner.workspace.bound()),
                &owner.bounds,
                &owner.workspace,
            )
            .expect("exact native handoff")
            .expect("exact conversion has an identified quantity");
        assert_eq!(identified.id(), unit(&context, target).id());
        Value::Quantity(quantity)
    });
    assert_same_outcome(
        &source_outcome,
        &native_outcome,
        "complete typed source/native outcome",
    );
    (source_outcome, context)
}

fn conversion_stops(declarations: &str, from: &str, to: &str, n: i64) {
    for edges in [0] {
        let (outcome, _) = conversion(
            declarations,
            from,
            to,
            n,
            ValueLimits {
                unit_edges: edges,
                ..limits()
            },
        );
        assert!(
            matches!(
                outcome,
                Outcome::Stopped(filament_exact::Stop::ValueLimit {
                    limit: LimitKind::UnitEdges,
                    ..
                })
            ),
            "{outcome:?}"
        );
    }
}

fn completed(outcome: Outcome<Value>, context: &AdmittedContext, target: &str, expected: Rational) {
    let Outcome::Completed(Value::Quantity(quantity)) = outcome else {
        panic!("required exact quantity: {outcome:?}");
    };
    assert_eq!(quantity.magnitude(), &expected);
    assert_eq!(quantity.unit(), &unit(context, target).id());
}

#[trace("FSpec-TC-187", "FSpec-FR-142")]
#[test]
fn original_affine_conversions_and_scale_one_alias_match_native_exactly() {
    bind(
        "U04",
        "Convert `0 degC` and `32 degF` to `K`",
        "both equal exact `5463/20 K`",
    );
    for (name, n) in [("degC", 0), ("degF", 32)] {
        let (outcome, context) = conversion(TEMPERATURE, name, "K", n, limits());
        completed(outcome, &context, "K", rational(5463, 20));
        conversion_stops(TEMPERATURE, name, "K", n);
    }
    bind(
        "U09b",
        "Declare a distinct unit key under `L` with scale one and convert it to `m`",
        "conversion succeeds exactly while source and target unit identities remain distinct",
    );
    let (outcome, context) = conversion(LENGTH, "metre_alias", "m", 7, limits());
    assert_eq!(
        unit(&context, "metre_alias").quantity_unit().dimension(),
        unit(&context, "m").quantity_unit().dimension()
    );
    let (
        filament_semantic_value::quantity::QuantityUnit::Declared(alias),
        filament_semantic_value::quantity::QuantityUnit::Declared(metre),
    ) = (
        unit(&context, "metre_alias").quantity_unit(),
        unit(&context, "m").quantity_unit(),
    )
    else {
        panic!("both original units are declared");
    };
    assert_ne!(alias.key(), metre.key());
    assert_eq!(alias.dimension_node(), metre.dimension_node());
    completed(outcome, &context, "m", rational(7, 1));
    conversion_stops(LENGTH, "metre_alias", "m", 7);
}

#[trace("FSpec-TC-187", "FSpec-FR-142")]
#[test]
fn original_u10_exact_tuple_and_named_final_denial_keep_full_prefix() {
    bind(
        "U10",
        "Convert `100 cm` to `m` with `ScalarLimitsV1 { integer_bits: 8, decimal_digits: 0, scale_expansion: 0, text_input_bytes: 0, text_scalars: 0, normalized_scalars: 0, unit_edges: 1, value_occurrences: 1, work_units: 6, result_units: 1, projection_bytes: 1 }`; then deny `unit.result-retain`",
        "the exact tuple returns `1 m`, with the largest amount `max(bits(100) + bits(1), bits(1) + bits(100)) = 8` at the multiply event; the denied named final charge returns incomplete without a partial quantity",
    );
    let (healthy, context) = conversion(LENGTH, "cm", "m", 100, limits());
    completed(healthy, &context, "m", rational(1, 1));
    let (stopped, _) = conversion(
        LENGTH,
        "cm",
        "m",
        100,
        ValueLimits {
            integer_bits: 6,
            ..limits()
        },
    );
    assert!(
        matches!(
            stopped,
            Outcome::Stopped(filament_exact::Stop::ValueLimit {
                limit: LimitKind::IntegerBits,
                ..
            })
        ),
        "{stopped:?}"
    );
}

#[trace("FSpec-TC-187", "FSpec-FR-142")]
#[test]
fn native_normalization_uses_original_admitted_dimension_maps() {
    bind(
        "U02",
        "Normalize `(L*T)/T` and `L^0`",
        "respectively `L` and the empty dimension; zero exponents are absent from each retained sorted map",
    );
    let source = format!(
        "{HEADER} {LENGTH} dimension T; unit s : T = rational(1, 1); function observe using v(a: Quantity<m>, b: Quantity<s>): Boolean pure {{ true }}"
    );
    let context = admitted(&source);
    let owner = support::request_owner::RequestOwner::new();
    let l = unit(&context, "m").quantity_unit().dimension();
    let t = unit(&context, "s").quantity_unit().dimension();
    let normalized = l
        .multiply(t, &owner.bounds, &owner.workspace)
        .expect("dimension product")
        .divide(t, &owner.bounds, &owner.workspace)
        .expect("dimension quotient");
    assert_eq!(&normalized, l);
    assert_eq!(
        normalized.exponents().collect::<Vec<_>>(),
        l.exponents().collect::<Vec<_>>()
    );
    assert!(
        normalized
            .exponents()
            .all(|(_, exponent)| exponent != &Integer::from(0_i64))
    );
    let empty = l
        .power(&Integer::from(0_i64), &owner.bounds, &owner.workspace)
        .expect("zero dimension power");
    assert!(empty.is_dimensionless());
    assert_eq!(empty.exponents().count(), 0);
}

#[trace("FSpec-TC-187", "FSpec-FR-142")]
#[test]
fn original_quantity_subnodes_preserve_native_normalized_compound_identities() {
    use filament_checked::node::NodeKind;
    use filament_exact::{ArithmeticOperator, ValueType};
    use filament_semantic_value::quantity::{QuantityOperation, UnitScope, evaluate_quantity_unit};

    bind(
        "U02",
        "Normalize `(L*T)/T` and `L^0`",
        "respectively `L` and the empty dimension; zero exponents are absent from each retained sorted map",
    );
    for expression in ["(1 m * 1 s) / 1 s", "1 m ^ 0"] {
        let source = format!(
            "{HEADER} {LENGTH} dimension T; unit s : T = rational(1, 1); function observe using v(): Boolean pure {{ {expression} = {expression} }}"
        );
        let checked = family_checked_source::checked(&source);
        let package = checked.package();
        let context = admitted(&source);
        let name = "observe";
        let function = package
            .checker_record()
            .checked()
            .functions()
            .function_by_identity(
                &package
                    .checker_record()
                    .function_identity(name)
                    .expect("authored identity"),
            )
            .expect("original checked equality body");
        let NodeKind::Equality(_, _, left, _) = function.body().kind() else {
            panic!("authored quantity equality: {:?}", function.body().kind());
        };
        let selected = function.body().at(*left);
        let ValueType::Quantity(original_unit) = selected.value_type() else {
            panic!("original operand has a quantity type");
        };
        let is_power = match selected.kind() {
            NodeKind::QuantityPower(_, _) => true,
            NodeKind::Quantity(ArithmeticOperator::Divide, product, _) => {
                assert!(matches!(
                    selected.at(*product).kind(),
                    NodeKind::Quantity(ArithmeticOperator::Multiply, _, _)
                ));
                false
            }
            other => panic!("actual original quantity operation: {other:?}"),
        };
        let metre = Quantity::new(rational(1, 1), unit(&context, "m").id());
        let second = Quantity::new(rational(1, 1), unit(&context, "s").id());
        for (bounded, owner) in [
            (
                true,
                support::request_owner::RequestOwner::with_limits(ValueLimits {
                    unit_edges: 0,
                    ..limits()
                }),
            ),
            (false, support::request_owner::RequestOwner::new()),
        ] {
            let mut source_context = owner.eval_context();
            let evaluation = fsl_eval::value::evaluate_closed_with_frame(
                &package,
                selected,
                function.slots(),
                Vec::new(),
                function.formed_units(),
                &mut source_context,
            )
            .expect("original selected quantity subtree evaluates");
            let FamilyOutcome::Evaluated(actual) = evaluation.outcome else {
                panic!("original quantity family");
            };
            assert!(evaluation.losses.is_empty());
            let mut scope = UnitScope::new(context.unit_table());
            let (native, identified) = if is_power {
                match evaluate_quantity_unit(
                    QuantityOperation::Power(
                        scope.resolve(&metre).expect("admitted metre"),
                        &Integer::from(0_i64),
                    ),
                    filament_canonical::Limits::new(owner.workspace.bound()),
                    &owner.bounds,
                    &owner.workspace,
                )
                .expect("native power")
                {
                    Outcome::Completed((quantity, unit)) => {
                        (Outcome::Completed(quantity), Some(unit))
                    }
                    Outcome::Stopped(stop) => (Outcome::Stopped(stop), None),
                }
            } else {
                match evaluate_quantity_unit(
                    QuantityOperation::Multiply(
                        scope.resolve(&metre).expect("admitted metre"),
                        scope.resolve(&second).expect("admitted second"),
                    ),
                    filament_canonical::Limits::new(owner.workspace.bound()),
                    &owner.bounds,
                    &owner.workspace,
                )
                .expect("native product")
                {
                    Outcome::Completed((quantity, product_unit)) => {
                        scope
                            .form(product_unit, &owner.bounds, &owner.workspace)
                            .expect("form product unit");
                        match evaluate_quantity_unit(
                            QuantityOperation::Divide(
                                scope
                                    .resolve(&quantity)
                                    .expect("genuine returned product unit"),
                                scope.resolve(&second).expect("admitted second"),
                            ),
                            filament_canonical::Limits::new(owner.workspace.bound()),
                            &owner.bounds,
                            &owner.workspace,
                        )
                        .expect("native quotient")
                        {
                            Outcome::Completed((quantity, unit)) => {
                                (Outcome::Completed(quantity), Some(unit))
                            }
                            Outcome::Stopped(stop) => (Outcome::Stopped(stop), None),
                        }
                    }
                    Outcome::Stopped(stop) => (Outcome::Stopped(stop), None),
                }
            };
            let native = lift(native, Value::Quantity);
            assert_same_outcome(
                &actual,
                &native,
                &format!("{expression} typed source/native outcome"),
            );
            // Forming the compound unit of a product walks a unit edge; a
            // zero power forms none, so it completes under the same ceiling.
            if bounded && !is_power {
                assert!(
                    matches!(
                        actual,
                        Outcome::Stopped(filament_exact::Stop::ValueLimit {
                            limit: LimitKind::UnitEdges,
                            ..
                        })
                    ),
                    "{actual:?}"
                );
                continue;
            }
            let identified = identified.expect("completed native unit");
            let Outcome::Completed(Value::Quantity(quantity)) = actual else {
                panic!("healthy subtree completes");
            };
            assert!(evaluation.location.is_none());
            assert_eq!(quantity.magnitude(), &rational(1, 1));
            assert_eq!(
                quantity.unit(),
                original_unit,
                "genuine original static compound identity"
            );
            assert_eq!(quantity.unit(), &identified.id());
            let terms = quantity
                .unit()
                .compound_terms()
                .expect("compound result identity");
            if is_power {
                assert!(terms.is_empty());
                assert_eq!(identified.unit().dimension().exponents().count(), 0);
            } else {
                let filament_semantic_value::quantity::QuantityUnit::Declared(m) =
                    unit(&context, "m").quantity_unit()
                else {
                    panic!("original declared m");
                };
                assert_eq!(terms, &[(m.root(), Integer::from(1_i64))]);
                assert_eq!(identified.unit().dimension(), m.dimension());
            }
            assert!(
                identified
                    .unit()
                    .dimension()
                    .exponents()
                    .all(|(_, exponent)| exponent != &Integer::from(0_i64))
            );
        }
    }
}
