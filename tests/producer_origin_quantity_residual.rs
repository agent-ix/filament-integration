// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-016-SC-02 / TC-096: remaining TC-201 quantity controls on admitted units.

#[path = "support/producer_origin.rs"]
mod producer_origin_support;
mod support;

use std::{collections::BTreeMap, sync::OnceLock};

use filament_canonical::Limits;
use filament_contract_ir::{CheckedNodeId, CheckedPackageV2, CheckedSemanticNodeV2, CheckedTerm};
use filament_exact::{
    CancelCause, CheckedInvariantCause, Decimal, DecimalType, IllTyped, IllTypedCause, Integer,
    IntegerInterval, LimitKind, NodeKey, Outcome, Quantity, Rational, RationalDomain, Refusal,
    RoundingMode, Stop, UnitId, Value as ExactValue, ValueLimits, ValueType,
};
use filament_semantic_value::{
    declaration::{
        EqualityOperand, EqualityOperator, TypeEnvironment, admits_equality_conversion,
        operand_value,
    },
    enumeration::EnumMemberIndex,
    quantity::{
        Conversion, ConvertedValue, HandoffRefusal, QuantityOperation, QuantityRefusal,
        QuantityTarget, QuantityUnit, UnitScope, UnitTable,
        convert_quantity as bounded_convert_quantity,
        evaluate_quantity as bounded_evaluate_quantity,
    },
    unit::{DimensionNode, NominalDeclaration, UnitGraph, UnitNode},
};
use fsl_foundation::node_wire::node_key_from_json;
use ix_trace_rs::trace;
use serde_json::Value;

const SOURCE_PATH: &str = "program.native";
const SOURCE: &str = "language \"ix:native\" edition \"1-draft\";\n\
    profile v = \"filament.value.complete/v1\";\n\
    dimension Length;\n\
    unit m : Length = rational(1, 1);\n\
    unit cm : Length = rational(1, 100) * m;\n\
    unit km : Length = rational(1000, 1) * m;\n\
    unit inch : Length = rational(127, 5000) * m;\n\
    dimension Area = Length ^ 2;\n\
    unit m2 : Area = rational(1, 1);\n\
    unit cm2 : Area = rational(1, 10000) * m2;\n\
    dimension Time;\n\
    unit s : Time = rational(1, 1);\n\
    dimension Mass;\n\
    unit kg : Mass = rational(1, 1);\n\
    dimension Torque = Mass * Length ^ 2 / Time ^ 2;\n\
    dimension Energy = Mass * Length ^ 2 / Time ^ 2;\n\
    unit N_m : Torque = rational(1, 1);\n\
    unit J : Energy = rational(1, 1);\n\
    dimension Temperature;\n\
    unit K : Temperature = rational(1, 1);\n\
    unit C : Temperature = rational(1, 1) * K + rational(5463, 20);\n\
    unit F : Temperature = rational(5, 9) * K + rational(45967, 180);\n\
    unit u1 : Temperature = rational(1, 1) * K + rational(10, 1);\n\
    unit u2 : Temperature = rational(1, 1) * u1 + rational(-10, 1);\n\
    unit u3 : Temperature = rational(1, 1) * C;\n\
    dimension Chain;\n\
    unit root : Chain = rational(1, 1);\n\
    unit source_mid : Chain = rational(2, 1) * root + rational(3, 1);\n\
    unit source_leaf : Chain = rational(-3, 1) * source_mid + rational(5, 1);\n\
    unit target_mid : Chain = rational(4, 1) * root + rational(-2, 1);\n\
    unit target_leaf : Chain = rational(3, 1) * target_mid + rational(7, 1);\n";

const UNIT_NAMES: [&str; 21] = [
    "m",
    "cm",
    "km",
    "inch",
    "m2",
    "cm2",
    "s",
    "kg",
    "N_m",
    "J",
    "K",
    "C",
    "F",
    "u1",
    "u2",
    "u3",
    "root",
    "source_mid",
    "source_leaf",
    "target_mid",
    "target_leaf",
];

const LIMITS: ValueLimits = ValueLimits {
    integer_bits: 1024,
    decimal_digits: 1024,
    scale_expansion: 1024,
    text_input_bytes: 1024,
    text_scalars: 1024,
    normalized_scalars: 1024,
    unit_edges: 1024,
    value_occurrences: 1024,
};

fn owner() -> support::request_owner::RequestOwner {
    support::request_owner::RequestOwner::with_limits(LIMITS)
}

fn convert_quantity(
    source: filament_semantic_value::quantity::UnitQuantity<'_>,
    unit: &QuantityUnit,
    target: &QuantityTarget,
    owner: &support::request_owner::RequestOwner,
) -> Result<Outcome<Conversion>, IllTyped> {
    bounded_convert_quantity(source, unit, target, &owner.bounds, &owner.workspace)
}

fn evaluate_quantity(
    operation: QuantityOperation<'_>,
    owner: &support::request_owner::RequestOwner,
) -> Result<Outcome<Quantity>, QuantityRefusal> {
    bounded_evaluate_quantity(operation, &owner.bounds, &owner.workspace)
}

fn integer(value: i64) -> Integer {
    Integer::from(value)
}

fn rational(numerator: i64, denominator: i64) -> Rational {
    let owner = owner();
    Rational::from_parts(
        &integer(numerator),
        &integer(denominator),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("nonzero denominator admits")
}

fn decimal(coefficient: i64, scale: u32) -> Decimal {
    let request = owner();
    Decimal::from_coefficient(
        Integer::from(coefficient),
        scale,
        &request.bounds,
        &request.workspace,
    )
    .expect("authored decimal admits")
}

/// A package is emitted by the Cargo-lock-selected FSL binary and admitted
/// by IR in this run. Refusal at either seam is a test failure.
fn admitted() -> &'static CheckedPackageV2 {
    static PACKAGE: OnceLock<CheckedPackageV2> = OnceLock::new();
    PACKAGE.get_or_init(|| {
        let mut source = SOURCE.to_owned();
        for unit in UNIT_NAMES {
            source.push_str(&format!(
                "function touch_{unit} using v(x: Quantity<{unit}>): Quantity<{unit}> pure {{ x }}\n"
            ));
        }
        producer_origin_support::emit_and_read_checked_v2(producer_origin_support::CheckedProducerRequest {
            source_path: SOURCE_PATH,
            source: &source,
            package_name: "agent-ix/it-016-quantity",
            models: &[],
            execution_points: None,
        })
    })
}

fn declaration(name: &str) -> &'static CheckedSemanticNodeV2 {
    let nodes: Vec<_> = admitted()
        .resolved_graph()
        .nodes
        .iter()
        .filter(|node| {
            node.declaration.as_ref().is_some_and(|declaration| {
                declaration
                    .qualified_name
                    .last()
                    .is_some_and(|part| &**part == name)
            })
        })
        .collect();
    let [node] = nodes.as_slice() else {
        panic!("expected one admitted {name}, got {}", nodes.len())
    };
    node
}

fn key(id: &CheckedNodeId) -> NodeKey {
    let owner = owner();
    let structural = admitted()
        .structural_key(id)
        .expect("admitted structural key");
    node_key_from_json(
        &serde_json::to_value(structural).expect("admitted structural key serializes"),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted structural ID decodes")
}

fn named_key(name: &str) -> NodeKey {
    key(&declaration(name).node_id)
}

fn body(name: &str) -> Value {
    let node = declaration(name);
    assert!(
        matches!(&node.body, CheckedTerm::NominalBody(_)),
        "{name} is nominal"
    );
    serde_json::to_value(&node.body).expect("admitted nominal body serializes")
}

fn body_key(body: &Value, field: &str) -> NodeKey {
    let id: CheckedNodeId = serde_json::from_value(body[field].clone())
        .unwrap_or_else(|error| panic!("admitted {field}: {error}"));
    key(&id)
}

fn body_rational(body: &Value, field: &str) -> Rational {
    let number = &body[field];
    let parse = |part: &str| {
        let spelling = number[part]
            .as_str()
            .unwrap_or_else(|| panic!("{field}.{part} is an integer"));
        Integer::from(
            spelling
                .parse::<i64>()
                .unwrap_or_else(|error| panic!("{field}.{part}: {error}")),
        )
    };
    let owner = owner();
    Rational::from_parts(
        &parse("numerator"),
        &parse("denominator"),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted rational denominator is nonzero")
}

fn graph() -> UnitGraph {
    let owner = owner();
    let dimensions = [
        "Length",
        "Area",
        "Time",
        "Mass",
        "Torque",
        "Energy",
        "Temperature",
        "Chain",
    ]
    .into_iter()
    .map(|name| {
        let record = body(name);
        assert_eq!(record["term"], "dimension");
        let terms = record["terms"]
            .as_array()
            .expect("admitted dimension has ordered terms")
            .iter()
            .map(|term| {
                let exponent = term["exponent"]
                    .as_str()
                    .expect("canonical exponent")
                    .parse::<i64>()
                    .map(Integer::from)
                    .expect("admitted integer exponent");
                (body_key(term, "dimension_node_id"), exponent)
            })
            .collect();
        (
            named_key(name),
            DimensionNode::checked(terms, NominalDeclaration::default())
                .expect("admitted dimension terms"),
        )
    })
    .collect::<BTreeMap<_, _>>();
    let units = UNIT_NAMES
        .into_iter()
        .map(|name| {
            let record = body(name);
            assert_eq!(record["term"], "unit");
            let dimension = body_key(&record, "dimension_node_id");
            let target = if record["target_unit_node_id"].is_null() {
                None
            } else {
                Some(body_key(&record, "target_unit_node_id"))
            };
            let unit = UnitNode::checked(
                dimension,
                target,
                body_rational(&record, "scale"),
                body_rational(&record, "offset"),
                NominalDeclaration::default(),
            )
            .expect("admitted unit edge");
            (named_key(name), unit)
        })
        .collect::<BTreeMap<_, _>>();
    UnitGraph::from_checked_nodes(&dimensions, &units, &owner.bounds, &owner.workspace)
        .expect("FSL's unit topology admits")
}

fn unit_table(graph: &UnitGraph) -> UnitTable {
    let owner = owner();
    UnitTable::declared(graph, &owner.bounds, &owner.workspace).expect("producer unit table admits")
}

fn unit_id(name: &str) -> UnitId {
    let graph = graph();
    let owner = owner();
    graph
        .declared_unit_id(named_key(name))
        .expect("producer declaration is a unit")
}

fn interval(lower: i64, upper: i64) -> IntegerInterval {
    let owner = owner();
    IntegerInterval::construct(
        integer(lower),
        integer(upper),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("authored integer interval admits")
}

fn rational_domain(upper: i64, denominator_upper: i64) -> RationalDomain {
    let request = owner();
    RationalDomain::construct(
        interval(0, upper),
        interval(1, denominator_upper),
        &request.bounds,
        &request.workspace,
    )
    .expect("authored rational domain admits")
}

fn decimal_type(upper: i64, min_scale: u64, max_scale: u64) -> DecimalType {
    let request = owner();
    DecimalType::from_bounds(
        integer(0),
        integer(upper),
        min_scale,
        max_scale,
        RoundingMode::Exact,
        &request.bounds,
        &request.workspace,
    )
    .expect("decimal type check completes")
    .expect("authored decimal type admits")
}

fn admits_conversion(source: &ValueType, target: &ValueType, scope: &UnitScope<'_>) -> bool {
    let request = owner();
    admits_equality_conversion(source, target, scope, &request.bounds, &request.workspace)
        .expect("equality conversion check completes")
}

fn compound_unit(
    graph: &UnitGraph,
    terms: &[(NodeKey, Integer)],
) -> filament_semantic_value::unit::CompoundUnit {
    let owner = owner();
    graph
        .compound_unit(terms, &owner.bounds, &owner.workspace)
        .expect("producer roots form a canonical compound unit")
}

fn compound_id(graph: &UnitGraph, terms: &[(NodeKey, Integer)]) -> UnitId {
    let unit = QuantityUnit::Compound(compound_unit(graph, terms));
    let owner = owner();
    unit.id(Limits::new(16_777_216), &owner.bounds, &owner.workspace)
        .expect("compound identity encoding completes")
        .expect("authored compound identity fits")
}

fn identified(
    conversion: &Conversion,
) -> Result<(Quantity, filament_semantic_value::quantity::IdentifiedUnit), HandoffRefusal> {
    let owner = owner();
    conversion
        .identified_quantity(Limits::new(16_777_216), &owner.bounds, &owner.workspace)
        .expect("quantity identity admission stays within the request bounds")
}

fn quantity(unit: &str, numerator: i64, denominator: i64) -> Quantity {
    Quantity::new(rational(numerator, denominator), unit_id(unit))
}

fn copy_value(value: &ExactValue, owner: &support::request_owner::RequestOwner) -> ExactValue {
    value
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("test value copy admits")
}

fn copy_type(value_type: &ValueType, owner: &support::request_owner::RequestOwner) -> ValueType {
    value_type
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("test type copy admits")
}

#[test]
#[trace("IT-016-SC-02", "TC-096", "TC-201", "FR-275-AC-23")]
fn admitted_energy_converts_through_first_compound_target_and_back_to_joule() {
    let graph = graph();
    let table = unit_table(&graph);
    let source = quantity("N_m", 1, 1);
    let mut terms = [
        (named_key("kg"), integer(1)),
        (named_key("m"), integer(2)),
        (named_key("s"), integer(-2)),
    ];
    terms.sort_by(|left, right| left.0.cmp(&right.0));
    let compound = QuantityUnit::Compound(compound_unit(&graph, &terms));
    let limits = ValueLimits {
        // The compound target's exponent -2 is itself a two-bit value.
        integer_bits: 2,
        decimal_digits: 0,
        scale_expansion: 0,
        text_input_bytes: 0,
        text_scalars: 0,
        normalized_scalars: 0,
        unit_edges: 0,
        value_occurrences: 1,
    };
    let first = support::request_owner::RequestOwner::with_limits(limits);
    let Outcome::Completed(converted) = convert_quantity(
        table.resolve(&source).expect("admitted N_m"),
        &compound,
        &QuantityTarget::Exact,
        &first,
    )
    .expect("equal admitted base dimensions") else {
        panic!("first compound target conversion completes");
    };
    assert_eq!(converted.value(), &ConvertedValue::Exact(rational(1, 1)));
    assert_eq!(converted.source(), &source);
    assert_eq!(converted.unit(), &compound);
    let first_owner = owner();
    let (carried, identified) = converted
        .identified_quantity(
            Limits::new(16_777_216),
            &first_owner.bounds,
            &first_owner.workspace,
        )
        .expect("identity handoff completes")
        .expect("compound identity");
    assert_eq!(carried.magnitude(), &rational(1, 1));
    assert_eq!(carried.unit(), &identified.id());
    assert_ne!(carried.unit(), &unit_id("J"));
    let mut scope = UnitScope::new(&table);
    assert_eq!(
        scope
            .form(identified, &first_owner.bounds, &first_owner.workspace)
            .expect("identified compound form resolves")
            .eq(carried.unit()),
        true
    );
    let second = support::request_owner::RequestOwner::with_limits(limits);
    let Outcome::Completed(back) = convert_quantity(
        scope
            .resolve(&carried)
            .expect("formed compound is readable"),
        table.get(unit_id("J")).expect("admitted J"),
        &QuantityTarget::Exact,
        &second,
    )
    .expect("equal admitted base dimensions") else {
        panic!("second declared target conversion completes");
    };
    let second_owner = owner();
    let (joules, _) = back
        .identified_quantity(
            Limits::new(16_777_216),
            &second_owner.bounds,
            &second_owner.workspace,
        )
        .expect("identity handoff completes")
        .expect("declared identity");
    assert_eq!(joules.magnitude(), &rational(1, 1));
    assert_eq!(joules.unit(), &unit_id("J"));
}

#[test]
#[trace("IT-016-SC-02", "TC-096", "TC-201", "FR-275-AC-23")]
fn admitted_integer_conversion_refuses_exact_quantity_handoff() {
    let graph = graph();
    let table = unit_table(&graph);
    let source = quantity("N_m", 1, 1);
    let mut charged = owner();
    let Outcome::Completed(converted) = convert_quantity(
        table.resolve(&source).expect("admitted N_m"),
        table.get(unit_id("N_m")).expect("admitted N_m"),
        &QuantityTarget::Integer {
            domain: interval(0, 10),
            rounding: RoundingMode::Exact,
        },
        &charged,
    )
    .expect("same admitted dimension") else {
        panic!("integer target conversion completes");
    };
    assert_eq!(identified(&converted), Err(HandoffRefusal::NotExact));
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-034", "FR-007-AC-12")]
fn admitted_quantity_operations_report_the_first_typed_cause() {
    let graph = graph();
    let table = unit_table(&graph);
    let metre = quantity("m", 1, 1);
    let kilometre = quantity("km", 1, 1);
    let kelvin = quantity("K", 1, 1);
    let celsius = quantity("C", 1, 1);
    let m = table.resolve(&metre).expect("admitted metre");
    let km = table.resolve(&kilometre).expect("admitted kilometre");
    let k = table.resolve(&kelvin).expect("admitted kelvin");
    let c = table.resolve(&celsius).expect("admitted celsius");
    for (operation, expected) in [
        (
            QuantityOperation::Add(m, c),
            IllTypedCause::IncompatibleDimensions,
        ),
        (
            QuantityOperation::Subtract(m, c),
            IllTypedCause::IncompatibleDimensions,
        ),
        (
            QuantityOperation::Add(c, k),
            IllTypedCause::AffineUnitArithmetic,
        ),
        (QuantityOperation::Add(m, km), IllTypedCause::DistinctUnits),
        (
            QuantityOperation::Subtract(m, km),
            IllTypedCause::DistinctUnits,
        ),
        (
            QuantityOperation::Multiply(c, k),
            IllTypedCause::AffineUnitArithmetic,
        ),
        (
            QuantityOperation::Divide(k, c),
            IllTypedCause::AffineUnitArithmetic,
        ),
        (
            QuantityOperation::Power(c, &integer(2)),
            IllTypedCause::AffineUnitArithmetic,
        ),
    ] {
        let mut charged = owner();
        assert_eq!(
            evaluate_quantity(operation, &charged).unwrap_err(),
            QuantityRefusal::IllTyped(IllTyped { cause: expected })
        );
    }
    for operation in [
        QuantityOperation::Multiply(km, k),
        QuantityOperation::Divide(km, k),
        QuantityOperation::Power(km, &integer(2)),
    ] {
        assert!(matches!(
            evaluate_quantity(operation, &owner()),
            Ok(Outcome::Completed(_))
        ));
    }
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-032", "FR-011-AC-6")]
fn admitted_quantity_huge_power_stops_at_the_integer_bit_bound() {
    let graph = graph();
    let table = unit_table(&graph);
    let base = quantity("m", 2, 1);
    let exponent = Integer::from(18_446_744_073_709_551_616_i128);
    let charged = support::request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits: 64,
        decimal_digits: 0,
        scale_expansion: 0,
        text_input_bytes: 0,
        text_scalars: 0,
        normalized_scalars: 0,
        unit_edges: 0,
        value_occurrences: 1,
    });
    let stopped = evaluate_quantity(
        QuantityOperation::Power(table.resolve(&base).expect("admitted metre"), &exponent),
        &charged,
    )
    .expect("power operation has a public typed outcome");
    assert!(matches!(
        stopped,
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 64,
            ..
        })
    ));
}

#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-02",
    "TC-201",
    "FR-007-AC-20",
    "FR-007-AC-23"
)]
fn admitted_noncommuting_multiedge_conversion_keeps_ordered_values() {
    let graph = graph();
    let table = unit_table(&graph);
    for (source, target, expected) in [
        (
            quantity("source_leaf", 2, 1),
            "target_leaf",
            rational(-25, 12),
        ),
        (
            quantity("target_leaf", -25, 12),
            "source_leaf",
            rational(2, 1),
        ),
    ] {
        let mut charged = owner();
        let Outcome::Completed(result) = convert_quantity(
            table.resolve(&source).expect("admitted source"),
            table.get(unit_id(target)).expect("admitted target"),
            &QuantityTarget::Exact,
            &charged,
        )
        .expect("same dimension") else {
            panic!("two-edge conversion completes");
        };
        assert_eq!(result.value(), &ConvertedValue::Exact(expected));
    }
}

#[test]
#[trace("IT-016-SC-02", "TC-096", "TC-201", "FR-275-AC-23")]
fn admitted_quantity_conversion_cancellation_retries_with_a_fresh_owner() {
    let graph = graph();
    let table = unit_table(&graph);
    let source = quantity("cm", 250, 1);
    let target = table.get(unit_id("m")).expect("admitted metre");
    let cancelled = support::request_owner::RequestOwner::cancelled(CancelCause::Deadline);
    assert!(matches!(
        convert_quantity(
            table.resolve(&source).expect("admitted centimetre"),
            target,
            &QuantityTarget::Exact,
            &cancelled,
        )
        .expect("cancellation returns an outcome"),
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Deadline,
        })
    ));
    let retry = owner();
    let Outcome::Completed(result) = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        target,
        &QuantityTarget::Exact,
        &retry,
    )
    .expect("same declared dimensions") else {
        panic!("fresh request completes the conversion");
    };
    assert_eq!(result.value(), &ConvertedValue::Exact(rational(5, 2)));
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-23")]
fn admitted_quantity_multiedge_and_affine_conversions_keep_values() {
    let graph = graph();
    let mut table = unit_table(&graph);
    let square_terms = [(named_key("m"), integer(2))];
    let insert_owner = owner();
    table
        .insert(
            QuantityUnit::Compound(compound_unit(&graph, &square_terms)),
            &insert_owner.bounds,
            &insert_owner.workspace,
        )
        .expect("compound identity insertion completes")
        .expect("compound area identity fits");
    for (source, target, expected) in [
        (quantity("inch", 1, 1), "cm", rational(127, 50)),
        (
            Quantity::new(rational(4, 1), compound_id(&graph, &square_terms)),
            "cm2",
            rational(40000, 1),
        ),
        (
            Quantity::new(rational(4, 1), compound_id(&graph, &square_terms)),
            "m2",
            rational(4, 1),
        ),
        (quantity("u2", 1, 1), "u1", rational(-9, 1)),
    ] {
        let mut charged = owner();
        let Outcome::Completed(result) = convert_quantity(
            table.resolve(&source).expect("admitted source"),
            table.get(unit_id(target)).expect("admitted target"),
            &QuantityTarget::Exact,
            &charged,
        )
        .expect("same dimension") else {
            panic!("listed conversion completes");
        };
        assert_eq!(result.value(), &ConvertedValue::Exact(expected));
    }
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-23")]
fn admitted_inch_conversion_reports_integer_bit_stops() {
    let graph = graph();
    let table = unit_table(&graph);
    let source = quantity("inch", 1, 1);
    // Only values are charged, not intermediate products: 127/50 cm needs
    // seven bits.
    for budget in [1, 6] {
        let owner = support::request_owner::RequestOwner::with_limits(ValueLimits {
            integer_bits: budget,
            ..LIMITS
        });
        let stopped = convert_quantity(
            table.resolve(&source).expect("admitted inch"),
            table.get(unit_id("cm")).expect("admitted centimetre"),
            &QuantityTarget::Exact,
            &owner,
        )
        .expect("same dimension");
        assert!(matches!(&stopped, Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits, bound, ..
        }) if *bound == budget));
    }
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-24")]
fn admitted_affine_units_refuse_arithmetic() {
    let graph = graph();
    let table = unit_table(&graph);
    let c1 = quantity("C", 1, 1);
    let c2 = quantity("C", 2, 1);
    let u1 = quantity("u1", 1, 1);
    let u3 = quantity("u3", 1, 1);
    let metre = quantity("m", 1, 1);
    let c1 = table.resolve(&c1).expect("admitted celsius");
    let c2 = table.resolve(&c2).expect("admitted celsius");
    for operation in [
        QuantityOperation::Add(c1, c2),
        QuantityOperation::Subtract(c1, c2),
        QuantityOperation::Multiply(c1, c2),
        QuantityOperation::Divide(c1, c2),
        QuantityOperation::Power(c1, &integer(2)),
        QuantityOperation::Add(
            table.resolve(&u1).expect("u1"),
            table.resolve(&u1).expect("u1"),
        ),
        QuantityOperation::Multiply(
            table.resolve(&u3).expect("u3"),
            table.resolve(&metre).expect("metre"),
        ),
    ] {
        let mut charged = owner();
        assert_eq!(
            evaluate_quantity(operation, &charged).unwrap_err(),
            QuantityRefusal::IllTyped(IllTyped {
                cause: IllTypedCause::AffineUnitArithmetic
            })
        );
    }
    let u2_one = quantity("u2", 1, 1);
    let u2_two = quantity("u2", 2, 1);
    let Outcome::Completed(sum) = evaluate_quantity(
        QuantityOperation::Add(
            table.resolve(&u2_one).expect("u2"),
            table.resolve(&u2_two).expect("u2"),
        ),
        &owner(),
    )
    .expect("u2 is non-affine") else {
        panic!("u2 addition completes");
    };
    assert_eq!(sum.magnitude(), &rational(3, 1));
    assert_eq!(sum.unit(), &unit_id("u2"));
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-25")]
fn admitted_conversion_denials_keep_typed_value_and_storage_stops() {
    let graph = graph();
    let mut table = unit_table(&graph);
    let square_terms = [(named_key("m"), integer(2))];
    let insert_owner = owner();
    table
        .insert(
            QuantityUnit::Compound(compound_unit(&graph, &square_terms)),
            &insert_owner.bounds,
            &insert_owner.workspace,
        )
        .expect("compound identity insertion completes")
        .expect("compound area identity fits");
    let source = quantity("cm", 100, 1);
    let starved =
        support::request_owner::RequestOwner::with_cancel(LIMITS, filament_exact::Cancel::new(), 0);
    let stopped = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        table.get(unit_id("m")).expect("admitted metre"),
        &QuantityTarget::Exact,
        &starved,
    )
    .expect("same dimension");
    assert!(matches!(stopped, Outcome::Stopped(Stop::Physical(_))));

    for (source, target, kind, limit) in [
        (quantity("inch", 1, 1), "cm", LimitKind::UnitEdges, 1),
        (quantity("u2", 1, 1), "u1", LimitKind::UnitEdges, 2),
        (
            Quantity::new(rational(4, 1), compound_id(&graph, &square_terms)),
            "cm2",
            LimitKind::IntegerBits,
            // 40000 cm2 needs sixteen bits.
            15,
        ),
        (quantity("inch", 1, 1), "cm", LimitKind::IntegerBits, 6),
    ] {
        let mut limits = LIMITS;
        match kind {
            LimitKind::UnitEdges => limits.unit_edges = limit,
            LimitKind::IntegerBits => limits.integer_bits = limit,
            _ => panic!("listed denial uses edge or arithmetic limit"),
        }
        let owner = support::request_owner::RequestOwner::with_limits(limits);
        let stopped = convert_quantity(
            table.resolve(&source).expect("admitted source"),
            table.get(unit_id(target)).expect("admitted target"),
            &QuantityTarget::Exact,
            &owner,
        )
        .expect("same dimension");
        assert!(matches!(&stopped, Outcome::Stopped(Stop::ValueLimit {
            limit: actual, bound, ..
        }) if *actual == kind && *bound == limit));
    }
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_quantity_equality_converts_left_operand_before_comparison() {
    let units = unit_table(&graph());
    let metre = unit_id("m");
    let centimetre = unit_id("cm");
    let types = TypeEnvironment::default().with_units(units);
    let request = owner();
    let checked = types
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::converted(
                ValueType::Quantity(unit_id("m")),
                ValueType::Quantity(unit_id("cm")),
            ),
            EqualityOperand::typed(ValueType::Quantity(unit_id("cm"))),
            &EnumMemberIndex::default(),
            &request.bounds,
            &request.workspace,
        )
        .expect("admitted metre converts to centimetre for equality");
    let left = ExactValue::Quantity(Quantity::new(rational(1, 1), unit_id("m")));
    let equal = ExactValue::Quantity(Quantity::new(rational(100, 1), unit_id("cm")));
    let unequal = ExactValue::Quantity(Quantity::new(rational(99, 1), unit_id("cm")));
    for (right, expected) in [(&equal, true), (&unequal, false)] {
        let charged = owner();
        assert_eq!(
            checked.evaluate(&types, &left, right, &charged.bounds, &charged.workspace),
            Outcome::Completed(expected)
        );
    }
    assert_eq!(
        types
            .check_equality(
                EqualityOperator::Equal,
                EqualityOperand::typed(ValueType::Quantity(unit_id("m"))),
                EqualityOperand::typed(ValueType::Quantity(unit_id("cm"))),
                &EnumMemberIndex::default(),
                &request.bounds,
                &request.workspace,
            )
            .unwrap_err(),
        filament_semantic_value::declaration::EqualityCheckError::IllTyped(IllTyped {
            cause: IllTypedCause::DistinctUnits
        })
    );
    assert_eq!(
        types
            .check_equality(
                EqualityOperator::Equal,
                EqualityOperand::typed(ValueType::Quantity(unit_id("m"))),
                EqualityOperand::typed(ValueType::Quantity(unit_id("s"))),
                &EnumMemberIndex::default(),
                &request.bounds,
                &request.workspace,
            )
            .unwrap_err(),
        filament_semantic_value::declaration::EqualityCheckError::IllTyped(IllTyped {
            cause: IllTypedCause::IncompatibleDimensions
        })
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_equality_operand_failures_keep_distinct_typed_causes() {
    let units = unit_table(&graph());
    let scope = UnitScope::new(&units);
    let types = TypeEnvironment::default().with_units(unit_table(&graph()));
    let failure = |operand: EqualityOperand, value: ExactValue, units: &UnitScope<'_>| {
        let owner = owner();
        operand_value(
            &types,
            &operand,
            &value,
            units,
            &owner.bounds,
            &owner.workspace,
        )
        .map(|_| ())
    };
    let refusal = |result, cause| {
        assert!(matches!(
            result,
            Err(Stop::Semantic(filament_exact::SemanticStop::Refused(
                Refusal::CheckedInvariant { cause: actual },
            ))) if actual == cause
        ));
    };
    refusal(
        failure(
            EqualityOperand::converted(ValueType::Boolean, ValueType::Integer),
            ExactValue::Boolean(true),
            &scope,
        ),
        CheckedInvariantCause::EqualityConversionShapeMismatch,
    );
    refusal(
        failure(
            EqualityOperand::converted(ValueType::Integer, ValueType::Int(interval(0, 0))),
            ExactValue::Integer(integer(1)),
            &scope,
        ),
        CheckedInvariantCause::EqualityOperandTargetNotAdmitted,
    );
    let decimal_type = ValueType::Decimal(decimal_type(10, 1, 1));
    refusal(
        failure(
            EqualityOperand::converted(decimal_type, ValueType::Integer),
            ExactValue::Decimal(decimal(5, 1)),
            &scope,
        ),
        CheckedInvariantCause::EqualityOperandNonIntegralDecimal,
    );
    let metre = unit_id("m");
    let second = unit_id("s");
    let one_metre = ExactValue::Quantity(Quantity::new(rational(1, 1), unit_id("m")));
    let missing = UnitTable::default();
    refusal(
        failure(
            EqualityOperand::converted(
                ValueType::Quantity(unit_id("m")),
                ValueType::Quantity(unit_id("s")),
            ),
            ExactValue::Quantity(Quantity::new(rational(1, 1), unit_id("m"))),
            &UnitScope::new(&missing),
        ),
        CheckedInvariantCause::EqualityUnitUnresolved,
    );
    refusal(
        failure(
            EqualityOperand::converted(ValueType::Quantity(metre), ValueType::Quantity(second)),
            one_metre,
            &scope,
        ),
        CheckedInvariantCause::EqualityQuantityConversionRejected {
            cause: IllTypedCause::IncompatibleDimensions,
        },
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_scalar_equality_conversion_rows_preserve_exact_values() {
    let units = unit_table(&graph());
    let scope = UnitScope::new(&units);
    let types = TypeEnvironment::default();
    let request = owner();
    let two = ExactValue::Integer(integer(2));
    let two_rational = ExactValue::Rational(rational(2, 1));
    let two_decimal = ExactValue::Decimal(decimal(20, 1));
    let cases = [
        (
            ValueType::Boolean,
            ValueType::Boolean,
            ExactValue::Boolean(true),
            ExactValue::Boolean(true),
        ),
        (
            ValueType::Int(interval(0, 3)),
            ValueType::Integer,
            copy_value(&two, &request),
            copy_value(&two, &request),
        ),
        (
            ValueType::Int(interval(0, 3)),
            ValueType::Int(interval(0, 5)),
            copy_value(&two, &request),
            copy_value(&two, &request),
        ),
        (
            ValueType::Int(interval(0, 3)),
            ValueType::Rational(rational_domain(5, 2)),
            copy_value(&two, &request),
            copy_value(&two_rational, &request),
        ),
        (
            ValueType::Int(interval(0, 3)),
            ValueType::Decimal(decimal_type(30, 1, 1)),
            copy_value(&two, &request),
            copy_value(&two_decimal, &request),
        ),
        (
            ValueType::Rational(rational_domain(3, 1)),
            ValueType::Rational(rational_domain(5, 2)),
            copy_value(&two_rational, &request),
            copy_value(&two_rational, &request),
        ),
        (
            ValueType::Rational(rational_domain(3, 1)),
            ValueType::Integer,
            copy_value(&two_rational, &request),
            copy_value(&two, &request),
        ),
        (
            ValueType::Rational(rational_domain(3, 1)),
            ValueType::Int(interval(0, 5)),
            copy_value(&two_rational, &request),
            copy_value(&two, &request),
        ),
        (
            ValueType::Rational(rational_domain(3, 1)),
            ValueType::Decimal(decimal_type(30, 1, 1)),
            copy_value(&two_rational, &request),
            copy_value(&two_decimal, &request),
        ),
        (
            ValueType::Decimal(decimal_type(30, 1, 1)),
            ValueType::Rational(rational_domain(30, 10)),
            copy_value(&two_decimal, &request),
            copy_value(&two_rational, &request),
        ),
        (
            ValueType::Decimal(decimal_type(30, 1, 1)),
            ValueType::Decimal(decimal_type(300, 1, 2)),
            copy_value(&two_decimal, &request),
            ExactValue::Decimal(decimal(200, 2)),
        ),
        (
            ValueType::Decimal(decimal_type(3, 0, 0)),
            ValueType::Integer,
            ExactValue::Decimal(decimal(2, 0)),
            copy_value(&two, &request),
        ),
        (
            ValueType::Decimal(decimal_type(3, 0, 0)),
            ValueType::Int(interval(0, 5)),
            ExactValue::Decimal(decimal(2, 0)),
            two,
        ),
    ];
    for (source, target, input, expected) in cases {
        let label = format!("{source:?} -> {target:?}");
        assert!(admits_conversion(&source, &target, &scope), "{label}");
        let owner = owner();
        let converted = operand_value(
            &types,
            &EqualityOperand::converted(source, target),
            &input,
            &scope,
            &owner.bounds,
            &owner.workspace,
        )
        .unwrap_or_else(|error| panic!("{label}: {error:?}"));
        match (converted.as_value(), expected) {
            (ExactValue::Boolean(actual), ExactValue::Boolean(expected)) => {
                assert_eq!(*actual, expected)
            }
            (ExactValue::Integer(actual), ExactValue::Integer(expected)) => {
                assert_eq!(*actual, expected)
            }
            (ExactValue::Rational(actual), ExactValue::Rational(expected)) => {
                assert_eq!(*actual, expected)
            }
            (ExactValue::Decimal(actual), ExactValue::Decimal(expected)) => {
                assert_eq!(actual.representation(), expected.representation())
            }
            (actual, expected) => panic!("{label}: {actual:?} != {expected:?}"),
        }
    }
    assert!(!admits_conversion(
        &ValueType::Int(interval(0, 3)),
        &ValueType::Boolean,
        &scope,
    ));
    assert!(!admits_conversion(
        &ValueType::Decimal(decimal_type(30, 1, 1)),
        &ValueType::Integer,
        &scope,
    ));
}
