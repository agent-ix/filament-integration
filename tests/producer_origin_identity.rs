// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-016 / TC-096: runtime identities originate in FSL source admitted by IR.

#[path = "support/producer_origin.rs"]
mod producer_origin_support;
mod support;

use std::{collections::BTreeMap, sync::OnceLock};

use filament_canonical::Limits;
use filament_contract_ir::{
    CheckedNodeId, CheckedNodeOwner, CheckedPackageV2, CheckedSemanticNodeV2, CheckedTerm,
};
use filament_exact::{
    Cancel, CancelCause, IllTypedCause, Integer, IntegerInterval, LimitKind, NodeKey, Outcome,
    Quantity, Rational, RoundingMode, Stop, Undefined, UnitDomain, UnitId, ValueLimits,
};
use filament_semantic_value::{
    enumeration::EnumDeclaration,
    quantity::{
        ConvertedValue, HandoffRefusal, QuantityOperation, QuantityRefusal, QuantityTarget,
        QuantityUnit, UnitQuantity, UnitTable, convert_quantity as bounded_convert_quantity,
        evaluate_quantity as bounded_evaluate_quantity,
    },
    semantic_node::SemanticGraphCause,
    unit::{CompoundUnitCause, DimensionNode, NominalDeclaration, UnitGraph, UnitNode},
};
use fsl_foundation::node_wire::node_key_from_json;
use ix_trace_rs::trace;
use serde_json::Value;
use support::request_owner::RequestOwner;

/// The path given to the producer is fixed and relative to its working directory.
const SOURCE_PATH: &str = "program.native";

/// Source authored for this integration test; no checked package or semantic
/// identity is stored as a fixture.
const SOURCE: &str = "language \"ix:native\" edition \"1-draft\";\n\
    profile v = \"filament.value.complete/v1\";\n\
    enum Phase { OPEN, SHUT }\n\
    dimension Length;\n\
    unit m : Length = rational(1, 1);\n\
    unit cm : Length = rational(1, 100) * m;\n\
    unit km : Length = rational(1000, 1) * m;\n\
    dimension Area = Length^2;\n\
    unit m2 : Area = rational(1, 1);\n\
    dimension Time;\n\
    unit s : Time = rational(1, 1);\n\
    dimension Temperature;\n\
    unit K : Temperature = rational(1, 1);\n\
    unit degC : Temperature = rational(1, 1) * K + rational(5463, 20);\n\
    function touch_m using v(x: Quantity<m>): Quantity<m> pure { x }\n\
    function touch_cm using v(x: Quantity<cm>): Quantity<cm> pure { x }\n\
    function touch_km using v(x: Quantity<km>): Quantity<km> pure { x }\n\
    function touch_m2 using v(x: Quantity<m2>): Quantity<m2> pure { x }\n\
    function touch_s using v(x: Quantity<s>): Quantity<s> pure { x }\n\
    function touch_K using v(x: Quantity<K>): Quantity<K> pure { x }\n\
    function touch_degC using v(x: Quantity<degC>): Quantity<degC> pure { x }\n\
    function keep using v(x: Int[0, 9]): Int[0, 9] pure { x }\n";

/// Run the lock-selected FSL producer and the IR reader. Either missing tool
/// or refused package fails the test at the source-to-reader seam.
fn admitted() -> &'static CheckedPackageV2 {
    static PACKAGE: OnceLock<CheckedPackageV2> = OnceLock::new();
    PACKAGE.get_or_init(|| emit_and_read(SOURCE))
}

fn emit_and_read(source_text: &str) -> CheckedPackageV2 {
    producer_origin_support::emit_and_read_checked_v2(
        producer_origin_support::CheckedProducerRequest {
            source_path: SOURCE_PATH,
            source: source_text,
            package_name: "agent-ix/it-016",
            models: &[],
            execution_points: None,
        },
    )
}

/// Select the exact admitted declaration, refusing absence or ambiguity.
fn declaration_node<'a>(package: &'a CheckedPackageV2, name: &str) -> &'a CheckedSemanticNodeV2 {
    let matches: Vec<_> = package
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
    let [node] = matches.as_slice() else {
        panic!(
            "expected one admitted declaration {name}, found {}",
            matches.len()
        );
    };
    assert!(
        matches!(
            &node.owner,
            Some(CheckedNodeOwner::Source { authority, identity })
                if authority.as_ref() == "local" && identity.as_ref() == "source:program.native"
        ),
        "{name} retains the producer's source owner: {:?}",
        node.owner
    );
    node
}

fn declaration_id(package: &CheckedPackageV2, name: &str) -> CheckedNodeId {
    declaration_node(package, name).node_id.clone()
}

/// Carry a key that came from the admitted IR graph into FSV's structural
/// identity representation. This does not construct an identity from parts.
fn admitted_key(package: &CheckedPackageV2, id: &CheckedNodeId) -> NodeKey {
    let structural = package
        .structural_key(id)
        .expect("node ID belongs to the admitted package");
    let wire = serde_json::to_value(structural).expect("structural key serializes");
    let owner = request_owner();
    node_key_from_json(&wire, &owner.bounds, &owner.workspace)
        .expect("admitted structural node ID is a NodeKey")
}

fn nominal_wire(node: &CheckedSemanticNodeV2) -> Value {
    assert!(matches!(&node.body, CheckedTerm::NominalBody(_)));
    serde_json::to_value(&node.body).expect("admitted nominal body serializes")
}

fn body_id(body: &Value, member: &str) -> CheckedNodeId {
    serde_json::from_value(body[member].clone())
        .unwrap_or_else(|error| panic!("admitted {member} ID: {error}"))
}

fn body_rational(body: &Value, member: &str) -> Rational {
    let owner = request_owner();
    let ratio = &body[member];
    let parse = |part: &str| {
        let spelling = ratio[part]
            .as_str()
            .unwrap_or_else(|| panic!("{member}.{part} is a canonical integer"));
        Integer::parse_canonical(spelling, &owner.bounds, &owner.workspace)
            .unwrap_or_else(|error| panic!("{member}.{part}: {error:?}"))
    };
    Rational::from_parts(
        &parse("numerator"),
        &parse("denominator"),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted rational has nonzero denominator")
}

/// TC-033's enum declaration checks consume a producer-origin declaration key.
#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-01", "TC-033", "FR-012-AC-4")]
fn admitted_enum_declaration_retains_member_order_and_typed_refusals() {
    let package = admitted();
    let phase_node = declaration_node(package, "Phase");
    let phase = admitted_key(package, &phase_node.node_id);
    let CheckedTerm::NominalBody(body) = &phase_node.body else {
        panic!("admitted Phase has a nominal body: {:?}", phase_node.body);
    };
    let (ordered, cases) = body.enum_details().expect("Phase is an admitted enum");
    let owner = request_owner();
    let declaration = EnumDeclaration::new(
        phase.clone(),
        ordered,
        cases.iter().map(|case| case.to_string()).collect(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("enum construction completes")
    .expect("the admitted enum cases are canonical");
    assert_eq!(declaration.key(), phase);
    assert_eq!(declaration.members(), ["OPEN", "SHUT"]);
    let mut member_cases = Vec::new();
    for node in &package.resolved_graph().nodes {
        if node.semantic_form.as_ref() != "enum_value" || node.semantic_type != phase_node.node_id {
            continue;
        }
        let CheckedTerm::Literal { value, .. } = &node.body else {
            panic!("admitted enum member is a literal: {:?}", node.body);
        };
        // The literal has no declaration and therefore no independent
        // owner; its checked semantic type names the source-owned enum.
        assert!(node.owner.is_none(), "enum member owner is its type");
        let case = value.as_str().expect("admitted case name");
        let member_key = admitted_key(package, &node.node_id);
        let member = declaration
            .member(case, member_key.clone(), &owner.bounds, &owner.workspace)
            .expect("enum membership completes")
            .expect("reader-admitted case belongs to its declaration");
        assert_eq!(member.declaration(), phase);
        assert_eq!(member.member(), member_key);
        member_cases.push(case);
    }
    member_cases.sort();
    assert_eq!(member_cases, ["OPEN", "SHUT"]);
    let refusal = declaration
        .member("ABSENT", phase, &owner.bounds, &owner.workspace)
        .expect("enum membership completes")
        .expect_err("a case outside the declaration refuses");
    assert_eq!(refusal.cause, SemanticGraphCause::UndeclaredCase);
    let phase = admitted_key(package, &phase_node.node_id);
    for members in [
        vec![],
        vec!["OPEN".to_owned(), "OPEN".to_owned()],
        vec!["not an identifier".to_owned()],
    ] {
        assert_eq!(
            EnumDeclaration::new(
                phase.clone(),
                ordered,
                members,
                &owner.bounds,
                &owner.workspace
            )
            .expect("enum construction completes")
            .expect_err("malformed admitted enum operation refuses")
            .cause,
            SemanticGraphCause::NonCanonicalPreimage
        );
    }
    assert_eq!(
        EnumDeclaration::new(
            phase,
            false,
            vec!["SHUT".to_owned(), "OPEN".to_owned()],
            &owner.bounds,
            &owner.workspace,
        )
        .expect("enum construction completes")
        .expect_err("unordered members must be sorted")
        .cause,
        SemanticGraphCause::UnsortedUnorderedMembers
    );
}

/// TC-033's unit consumer uses the exact dimension and unit identities IR
/// admitted from emitted source, including the target edge between two units.
struct AdmittedUnits {
    graph: UnitGraph,
    dimension: NodeKey,
    metre: NodeKey,
    centimetre: NodeKey,
    kilometre: NodeKey,
    second: NodeKey,
    kelvin: NodeKey,
    celsius: NodeKey,
    square_metre: NodeKey,
}

fn admitted_units() -> AdmittedUnits {
    admitted_units_from_package(admitted())
}

fn admitted_units_from_package(package: &CheckedPackageV2) -> AdmittedUnits {
    let dimension_id = declaration_id(package, "Length");
    let dimension = admitted_key(package, &dimension_id);
    let time_id = declaration_id(package, "Time");
    let time = admitted_key(package, &time_id);
    let metre_id = declaration_id(package, "m");
    let metre = admitted_key(package, &metre_id);
    let centimetre_id = declaration_id(package, "cm");
    let centimetre = admitted_key(package, &centimetre_id);
    let kilometre_id = declaration_id(package, "km");
    let kilometre = admitted_key(package, &kilometre_id);
    let second_id = declaration_id(package, "s");
    let second = admitted_key(package, &second_id);
    let temperature_id = declaration_id(package, "Temperature");
    let temperature = admitted_key(package, &temperature_id);
    let kelvin_id = declaration_id(package, "K");
    let kelvin = admitted_key(package, &kelvin_id);
    let celsius_id = declaration_id(package, "degC");
    let celsius = admitted_key(package, &celsius_id);
    let area_id = declaration_id(package, "Area");
    let area = admitted_key(package, &area_id);
    let square_metre_id = declaration_id(package, "m2");
    let square_metre = admitted_key(package, &square_metre_id);
    let dimension_body = nominal_wire(declaration_node(package, "Length"));
    assert_eq!(dimension_body["term"], "dimension");
    assert_eq!(dimension_body["terms"], serde_json::json!([]));
    let metre_body = nominal_wire(declaration_node(package, "m"));
    let centimetre_body = nominal_wire(declaration_node(package, "cm"));
    let kilometre_body = nominal_wire(declaration_node(package, "km"));
    let second_body = nominal_wire(declaration_node(package, "s"));
    let kelvin_body = nominal_wire(declaration_node(package, "K"));
    let celsius_body = nominal_wire(declaration_node(package, "degC"));
    let area_body = nominal_wire(declaration_node(package, "Area"));
    let square_metre_body = nominal_wire(declaration_node(package, "m2"));
    assert_eq!(metre_body["term"], "unit");
    assert_eq!(centimetre_body["term"], "unit");
    assert_eq!(body_id(&metre_body, "dimension_node_id"), dimension_id);
    assert_eq!(body_id(&centimetre_body, "dimension_node_id"), dimension_id);
    assert_eq!(body_id(&kilometre_body, "dimension_node_id"), dimension_id);
    assert_eq!(body_id(&second_body, "dimension_node_id"), time_id);
    assert_eq!(body_id(&kelvin_body, "dimension_node_id"), temperature_id);
    assert_eq!(body_id(&celsius_body, "dimension_node_id"), temperature_id);
    assert_eq!(body_id(&square_metre_body, "dimension_node_id"), area_id);
    assert!(metre_body["target_unit_node_id"].is_null());
    assert_eq!(body_id(&centimetre_body, "target_unit_node_id"), metre_id);
    assert_eq!(body_id(&kilometre_body, "target_unit_node_id"), metre_id);
    assert!(second_body["target_unit_node_id"].is_null());
    assert!(kelvin_body["target_unit_node_id"].is_null());
    assert_eq!(body_id(&celsius_body, "target_unit_node_id"), kelvin_id);
    assert!(square_metre_body["target_unit_node_id"].is_null());
    let area_terms = area_body["terms"]
        .as_array()
        .expect("admitted Area has dimension terms")
        .iter()
        .map(|term| {
            let owner = request_owner();
            let id: CheckedNodeId = serde_json::from_value(term["dimension_node_id"].clone())
                .expect("admitted base dimension ID");
            let exponent = term["exponent"].as_str().expect("canonical exponent");
            let exponent = Integer::parse_canonical(exponent, &owner.bounds, &owner.workspace)
                .expect("admitted integer exponent");
            (admitted_key(package, &id), exponent)
        })
        .collect();
    let dimension_pairs = [
        (
            dimension.clone(),
            DimensionNode::checked(Vec::new(), NominalDeclaration::default())
                .expect("base dimension"),
        ),
        (
            time.clone(),
            DimensionNode::checked(Vec::new(), NominalDeclaration::default())
                .expect("second base dimension"),
        ),
        (
            temperature.clone(),
            DimensionNode::checked(Vec::new(), NominalDeclaration::default())
                .expect("temperature base dimension"),
        ),
        (
            area.clone(),
            DimensionNode::checked(area_terms, NominalDeclaration::default())
                .expect("admitted derived area"),
        ),
    ];
    let dimensions = BTreeMap::from(dimension_pairs);
    let unit_pairs = [
        (
            metre.clone(),
            UnitNode::checked(
                dimension.clone(),
                None,
                body_rational(&metre_body, "scale"),
                body_rational(&metre_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("canonical root"),
        ),
        (
            centimetre.clone(),
            UnitNode::checked(
                dimension.clone(),
                Some(metre.clone()),
                body_rational(&centimetre_body, "scale"),
                body_rational(&centimetre_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("derived unit"),
        ),
        (
            kilometre.clone(),
            UnitNode::checked(
                dimension.clone(),
                Some(metre.clone()),
                body_rational(&kilometre_body, "scale"),
                body_rational(&kilometre_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("kilometre edge"),
        ),
        (
            second.clone(),
            UnitNode::checked(
                time,
                None,
                body_rational(&second_body, "scale"),
                body_rational(&second_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("second canonical root"),
        ),
        (
            kelvin.clone(),
            UnitNode::checked(
                temperature.clone(),
                None,
                body_rational(&kelvin_body, "scale"),
                body_rational(&kelvin_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("kelvin canonical root"),
        ),
        (
            celsius.clone(),
            UnitNode::checked(
                temperature,
                Some(kelvin.clone()),
                body_rational(&celsius_body, "scale"),
                body_rational(&celsius_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("affine Celsius unit"),
        ),
        (
            square_metre.clone(),
            UnitNode::checked(
                area,
                None,
                body_rational(&square_metre_body, "scale"),
                body_rational(&square_metre_body, "offset"),
                NominalDeclaration::default(),
            )
            .expect("area canonical root"),
        ),
    ];
    let units = BTreeMap::from(unit_pairs);
    let graph = unit_graph(&dimensions, &units);
    AdmittedUnits {
        graph,
        dimension,
        metre,
        centimetre,
        kilometre,
        second,
        kelvin,
        celsius,
        square_metre,
    }
}

#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-01",
    "TC-033",
    "FR-012-AC-5",
    "FR-011-AC-7"
)]
fn admitted_unit_graph_preserves_declared_owners_and_target_order() {
    let admitted = admitted_units();
    assert!(admitted.graph.dimension(admitted.dimension).is_some());
    assert!(admitted.graph.unit(admitted.metre).is_some());
    assert!(admitted.graph.unit(admitted.centimetre).is_some());
    assert!(admitted.graph.unit(admitted.kilometre).is_some());
    assert!(admitted.graph.unit(admitted.second).is_some());
    assert!(admitted.graph.unit(admitted.kelvin).is_some());
    assert!(admitted.graph.unit(admitted.celsius).is_some());
    assert!(admitted.graph.unit(admitted.square_metre).is_some());
    assert_eq!(admitted.graph.units().count(), 7);
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-01", "TC-033", "FR-012-AC-5")]
fn admitted_graph_has_the_same_canonical_dimensions_in_both_insertion_orders() {
    let time_block = "dimension Time;\nunit s : Time = rational(1, 1);\n";
    let temperature_block = "dimension Temperature;\nunit K : Temperature = rational(1, 1);\nunit degC : Temperature = rational(1, 1) * K + rational(5463, 20);\n";
    let original = format!("{time_block}{temperature_block}");
    assert!(
        SOURCE.contains(&original),
        "the source order being varied exists"
    );
    let reversed = SOURCE.replacen(&original, &format!("{temperature_block}{time_block}"), 1);
    let reordered_package = emit_and_read(&reversed);
    let forward = admitted_units();
    let reverse = admitted_units_from_package(&reordered_package);
    for admitted in [&forward, &reverse] {
        let length = admitted
            .graph
            .dimension(admitted.dimension.clone())
            .expect("admitted Length dimension");
        assert_eq!(
            length.exponents().collect::<Vec<_>>(),
            vec![(admitted.dimension.clone(), &Integer::from(1_i64))]
        );
        let square = admitted
            .graph
            .unit(admitted.square_metre.clone())
            .expect("admitted square metre unit");
        assert_eq!(
            square.dimension().exponents().collect::<Vec<_>>(),
            vec![(admitted.dimension.clone(), &Integer::from(2_i64))]
        );
        let keys: Vec<_> = admitted.graph.units().map(|unit| unit.key()).collect();
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
    }
    let compound = |admitted: &AdmittedUnits| {
        let mut terms = [
            (admitted.metre.clone(), Integer::from(2_i64)),
            (admitted.second.clone(), Integer::from(-2_i64)),
        ];
        terms.sort_by(|left, right| left.0.cmp(&right.0));
        compound_unit(&admitted.graph, &terms)
            .expect("both admitted roots form a canonical compound")
    };
    let forward_compound = compound(&forward);
    let reverse_compound = compound(&reverse);
    assert_eq!(forward_compound, reverse_compound);
    assert_eq!(
        compound_id(&forward_compound),
        compound_id(&reverse_compound)
    );
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-01", "TC-033", "FR-012-AC-5")]
fn admitted_root_units_have_canonical_compound_terms_and_order_refusal() {
    let admitted = admitted_units();
    let mut roots = [admitted.metre, admitted.second];
    roots.sort();
    let terms = [
        (roots[0].clone(), Integer::from(1_i64)),
        (roots[1].clone(), Integer::from(-1_i64)),
    ];
    let compound =
        compound_unit(&admitted.graph, &terms).expect("admitted roots form a compound unit");
    let actual: Vec<_> = compound
        .terms()
        .map(|(key, exponent)| (key.clone(), copy_integer(exponent)))
        .collect();
    assert_eq!(actual, terms);
    let reversed = [
        (terms[1].0.clone(), copy_integer(&terms[1].1)),
        (terms[0].0.clone(), copy_integer(&terms[0].1)),
    ];
    let refused = compound_unit(&admitted.graph, &reversed).expect_err("unsorted terms refuse");
    assert!(
        matches!(refused, filament_semantic_value::unit::CompoundUnitError::Invalid(error) if error.cause == CompoundUnitCause::UnsortedTerms)
    );
    let different = compound_unit(
        &admitted.graph,
        &[
            (terms[0].0.clone(), copy_integer(&terms[0].1)),
            (terms[1].0.clone(), Integer::from(-2_i64)),
        ],
    )
    .expect("different nonzero exponent admits");
    assert_ne!(compound, different);
    assert!(actual.iter().all(|(_, exponent)| !exponent.is_zero()));
}

/// The same root read from FSL bytes retains its declared identity even when
/// FSV derives a one-term compound over it.
#[test]
#[trace("IT-016-SC-03", "IT-016-SC-05", "TC-096", "FR-275-AC-23")]
fn admitted_declared_root_differs_from_its_derived_compound_arm() {
    let admitted = admitted_units();
    let root = admitted.metre;
    let declared = declared_id(&admitted.graph, root.clone());
    let compound = compound_id(
        &compound_unit(&admitted.graph, &[(root.clone(), Integer::from(1_i64))])
            .expect("the reader-admitted root forms a compound"),
    );
    assert_eq!(declared.domain(), UnitDomain::Declared);
    assert_eq!(declared.declared_key(), Some(&root));
    assert_eq!(compound.domain(), UnitDomain::Compound);
    assert_eq!(
        compound.compound_terms(),
        Some([(root, Integer::from(1_i64))].as_slice())
    );
    assert_ne!(declared, compound);
    assert!(declared < compound);
}

fn request_owner() -> RequestOwner {
    RequestOwner::new()
}

fn rational(numerator: Integer, denominator: Integer) -> Rational {
    let owner = request_owner();
    Rational::from_parts(&numerator, &denominator, &owner.bounds, &owner.workspace)
        .expect("fixture rational admits under its request owner")
}

fn integer_rational(value: Integer) -> Rational {
    rational(value, Integer::one())
}

fn unit_graph(
    dimensions: &BTreeMap<NodeKey, DimensionNode>,
    units: &BTreeMap<NodeKey, UnitNode>,
) -> UnitGraph {
    let owner = request_owner();
    UnitGraph::from_checked_nodes(dimensions, units, &owner.bounds, &owner.workspace)
        .expect("authored unit graph admits under its request owner")
}

fn unit_graph_cause(
    dimensions: &BTreeMap<NodeKey, DimensionNode>,
    units: &BTreeMap<NodeKey, UnitNode>,
) -> SemanticGraphCause {
    let owner = request_owner();
    match UnitGraph::from_checked_nodes(dimensions, units, &owner.bounds, &owner.workspace)
        .expect_err("authored malformed unit graph refuses")
    {
        filament_semantic_value::unit::UnitGraphError::Invalid(invalid) => invalid.cause,
        filament_semantic_value::unit::UnitGraphError::Stopped(stop) => {
            panic!("unit graph refusal unexpectedly stopped: {stop:?}")
        }
    }
}

fn unit_table(graph: &UnitGraph) -> UnitTable {
    let owner = request_owner();
    UnitTable::declared(graph, &owner.bounds, &owner.workspace)
        .expect("authored unit table admits under its request owner")
}

fn declared_id(graph: &UnitGraph, key: NodeKey) -> UnitId {
    graph
        .declared_unit_id(key)
        .expect("producer-origin key names an admitted unit")
}

fn compound_unit(
    graph: &UnitGraph,
    terms: &[(NodeKey, Integer)],
) -> Result<
    filament_semantic_value::unit::CompoundUnit,
    filament_semantic_value::unit::CompoundUnitError,
> {
    let owner = request_owner();
    graph.compound_unit(terms, &owner.bounds, &owner.workspace)
}

fn compound_id(value: &filament_semantic_value::unit::CompoundUnit) -> UnitId {
    let owner = request_owner();
    let terms = value
        .terms()
        .map(|(key, exponent)| (key.clone(), copy_integer(exponent)))
        .collect();
    UnitId::from_compound_terms(terms, &owner.bounds, &owner.workspace)
        .expect("compound identity admits under its request owner")
}

fn copy_integer(value: &Integer) -> Integer {
    let owner = request_owner();
    value
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("fixture integer copies under owner")
}

fn convert_quantity(
    source: UnitQuantity<'_>,
    unit: &QuantityUnit,
    target: &QuantityTarget,
    owner: &RequestOwner,
) -> Result<Outcome<filament_semantic_value::quantity::Conversion>, filament_exact::IllTyped> {
    bounded_convert_quantity(source, unit, target, &owner.bounds, &owner.workspace)
}

fn evaluate_quantity(
    operation: QuantityOperation<'_>,
    owner: &RequestOwner,
) -> Result<Outcome<Quantity>, QuantityRefusal> {
    bounded_evaluate_quantity(operation, &owner.bounds, &owner.workspace)
}

/// The former TC-201 consumer path reads the package's declared unit IDs.
/// The expected centimetre conversion is an independent rational oracle.
#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-02",
    "TC-201",
    "FR-007-AC-20",
    "FR-007-AC-21"
)]
fn admitted_units_convert_exactly_and_incompatible_dimensions_refuse() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(250_i64)),
        declared_id(&admitted.graph, admitted.centimetre.clone()),
    );
    let target = table
        .get(declared_id(&admitted.graph, admitted.metre.clone()))
        .expect("admitted metre");
    let observed = request_owner();
    let Outcome::Completed(conversion) = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        target,
        &QuantityTarget::Exact,
        &observed,
    )
    .expect("same dimension") else {
        panic!("exact conversion completes");
    };
    assert_eq!(
        conversion.value(),
        &ConvertedValue::Exact(rational(Integer::from(5_i64), Integer::from(2_i64)))
    );
    assert_eq!(conversion.unit(), target);

    let incompatible = table
        .get(declared_id(&admitted.graph, admitted.second))
        .expect("admitted second");
    let refused_owner = request_owner();
    let refusal = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        incompatible,
        &QuantityTarget::Exact,
        &refused_owner,
    )
    .expect_err("length does not convert to time");
    assert_eq!(refusal.cause, IllTypedCause::IncompatibleDimensions);
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-20")]
fn admitted_centimetres_match_an_independent_fraction_oracle() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let target = table
        .get(declared_id(&admitted.graph, admitted.metre))
        .expect("admitted metre");
    for numerator in -20_i64..=20 {
        for denominator in 1_i64..=20 {
            let value = rational(Integer::from(numerator), Integer::from(denominator));
            let source = Quantity::new(
                value,
                declared_id(&admitted.graph, admitted.centimetre.clone()),
            );
            let Outcome::Completed(conversion) = convert_quantity(
                table.resolve(&source).expect("admitted centimetre"),
                target,
                &QuantityTarget::Exact,
                &request_owner(),
            )
            .expect("same dimension") else {
                panic!("fraction conversion completes");
            };
            let expected = rational(Integer::from(numerator), Integer::from(denominator * 100));
            assert_eq!(
                conversion.value(),
                &ConvertedValue::Exact(expected),
                "source={numerator}/{denominator} cm"
            );
        }
    }
}

/// TC-201's old i128 oracle varied both edge scales and offsets. One authored
/// source declares each edge once, so all 256 source/target pairs retain keys
/// from one emitted and IR-admitted package.
#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-20")]
fn admitted_scale_and_offset_matrix_matches_independent_i128_oracle() {
    const SCALES: [(i128, i128); 4] = [(-3, 7), (1, 2), (2, 3), (3, 1)];
    const OFFSETS: [(i128, i128); 4] = [(-1, 2), (0, 1), (1, 3), (7, 10)];
    const VALUES: [i128; 6] = [-2, -1, 0, 1, 2, i64::MAX as i128 + 1_000_003];
    let mut source = String::from(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         dimension Length;\n\
         unit root : Length = rational(1, 1);\n",
    );
    source.push_str("function touch_root using v(x: Quantity<root>): Quantity<root> pure { x }\n");
    for (scale_index, &(numerator, denominator)) in SCALES.iter().enumerate() {
        for (offset_index, &(offset, divisor)) in OFFSETS.iter().enumerate() {
            source.push_str(&format!(
                "unit u{scale_index}{offset_index} : Length = \
                 rational({numerator}, {denominator}) * root + \
                 rational({offset}, {divisor});\n"
            ));
            source.push_str(&format!(
                "function touch_u{scale_index}{offset_index} using v(x: \
                 Quantity<u{scale_index}{offset_index}>): \
                 Quantity<u{scale_index}{offset_index}> pure {{ x }}\n"
            ));
        }
    }
    source.push_str("function keep using v(x: Int[0, 9]): Int[0, 9] pure { x }\n");
    let package = emit_and_read(&source);
    let dimension_id = declaration_id(&package, "Length");
    let dimension = admitted_key(&package, &dimension_id);
    let root_id = declaration_id(&package, "root");
    let root = admitted_key(&package, &root_id);
    let root_body = nominal_wire(declaration_node(&package, "root"));
    assert_eq!(body_id(&root_body, "dimension_node_id"), dimension_id);
    assert!(root_body["target_unit_node_id"].is_null());
    let dimensions = BTreeMap::from([(
        dimension.clone(),
        DimensionNode::checked(Vec::new(), NominalDeclaration::default()).expect("base dimension"),
    )]);
    let mut units = BTreeMap::from([(
        root.clone(),
        UnitNode::checked(
            dimension.clone(),
            None,
            body_rational(&root_body, "scale"),
            body_rational(&root_body, "offset"),
            NominalDeclaration::default(),
        )
        .expect("canonical root"),
    )]);
    let mut keys = Vec::new();
    for scale_index in 0..SCALES.len() {
        for offset_index in 0..OFFSETS.len() {
            let name = format!("u{scale_index}{offset_index}");
            let id = declaration_id(&package, &name);
            let key = admitted_key(&package, &id);
            let body = nominal_wire(declaration_node(&package, &name));
            assert_eq!(body_id(&body, "dimension_node_id"), dimension_id);
            assert_eq!(body_id(&body, "target_unit_node_id"), root_id);
            units.insert(
                key.clone(),
                UnitNode::checked(
                    dimension.clone(),
                    Some(root.clone()),
                    body_rational(&body, "scale"),
                    body_rational(&body, "offset"),
                    NominalDeclaration::default(),
                )
                .expect("admitted scale and offset"),
            );
            keys.push(key);
        }
    }
    let graph = unit_graph(&dimensions, &units);
    let table = unit_table(&graph);
    let multiply = |(an, ad): (i128, i128), (bn, bd): (i128, i128)| (an * bn, ad * bd);
    let subtract = |(an, ad): (i128, i128), (bn, bd): (i128, i128)| (an * bd - bn * ad, ad * bd);
    let add = |(an, ad): (i128, i128), (bn, bd): (i128, i128)| (an * bd + bn * ad, ad * bd);
    for (source_scale_index, &(source_scale_n, source_scale_d)) in SCALES.iter().enumerate() {
        for (source_offset_index, &(source_offset_n, source_offset_d)) in OFFSETS.iter().enumerate()
        {
            let source_unit = &keys[source_scale_index * OFFSETS.len() + source_offset_index];
            for (target_scale_index, &(target_scale_n, target_scale_d)) in SCALES.iter().enumerate()
            {
                for (target_offset_index, &(target_offset_n, target_offset_d)) in
                    OFFSETS.iter().enumerate()
                {
                    let target_unit =
                        &keys[target_scale_index * OFFSETS.len() + target_offset_index];
                    let target = table
                        .get(declared_id(&graph, target_unit.clone()))
                        .expect("admitted target unit");
                    for value in VALUES {
                        let quantity = Quantity::new(
                            integer_rational(Integer::from(value)),
                            declared_id(&graph, source_unit.clone()),
                        );
                        let Outcome::Completed(converted) = convert_quantity(
                            table.resolve(&quantity).expect("admitted source unit"),
                            target,
                            &QuantityTarget::Exact,
                            &request_owner(),
                        )
                        .expect("same dimension") else {
                            panic!("admitted scale/offset conversion completes");
                        };
                        // Independent i128 fraction arithmetic: map through the
                        // canonical root, then invert the target edge.
                        let canonical = add(
                            multiply((value, 1), (source_scale_n, source_scale_d)),
                            (source_offset_n, source_offset_d),
                        );
                        let shifted = subtract(canonical, (target_offset_n, target_offset_d));
                        let (expected_n, expected_d) =
                            multiply(shifted, (target_scale_d, target_scale_n));
                        let expected =
                            rational(Integer::from(expected_n), Integer::from(expected_d));
                        assert_eq!(
                            converted.value(),
                            &ConvertedValue::Exact(expected),
                            "source {source_scale_n}/{source_scale_d} + \
                             {source_offset_n}/{source_offset_d}, target \
                             {target_scale_n}/{target_scale_d} + \
                             {target_offset_n}/{target_offset_d}, value {value}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-23")]
fn admitted_conversion_preserves_exact_value() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(100_i64)),
        declared_id(&admitted.graph, admitted.centimetre),
    );
    let owner = request_owner();
    let Outcome::Completed(converted) = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        table
            .get(declared_id(&admitted.graph, admitted.metre))
            .expect("admitted metre"),
        &QuantityTarget::Exact,
        &owner,
    )
    .expect("same dimension") else {
        panic!("centimetres to metres complete");
    };
    assert_eq!(
        converted.value(),
        &ConvertedValue::Exact(integer_rational(Integer::from(1_i64)))
    );
}

#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-02",
    "TC-201",
    "FR-007-AC-22",
    "FR-007-AC-24"
)]
fn admitted_affine_unit_converts_exactly_and_refuses_arithmetic() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(0_i64)),
        declared_id(&admitted.graph, admitted.celsius),
    );
    let target = table
        .get(declared_id(&admitted.graph, admitted.kelvin))
        .expect("admitted kelvin");
    let Outcome::Completed(conversion) = convert_quantity(
        table.resolve(&source).expect("admitted Celsius"),
        target,
        &QuantityTarget::Exact,
        &request_owner(),
    )
    .expect("same dimension") else {
        panic!("Celsius to Kelvin completes");
    };
    assert_eq!(
        conversion.value(),
        &ConvertedValue::Exact(rational(Integer::from(5463_i64), Integer::from(20_i64)))
    );
    let refused_owner = request_owner();
    let refusal = evaluate_quantity(
        QuantityOperation::Add(
            table.resolve(&source).expect("admitted Celsius"),
            table.resolve(&source).expect("admitted Celsius"),
        ),
        &refused_owner,
    )
    .expect_err("affine addition refuses before evaluation");
    assert_eq!(
        refusal,
        QuantityRefusal::IllTyped(filament_exact::IllTyped {
            cause: IllTypedCause::AffineUnitArithmetic,
        })
    );
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-25")]
fn admitted_conversion_retention_denial_is_a_typed_storage_stop() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(100_i64)),
        declared_id(&admitted.graph, admitted.centimetre),
    );
    let owner = RequestOwner::with_cancel(
        support::request_owner::test_value_limits(),
        Cancel::new(),
        0,
    );
    let Outcome::Stopped(Stop::Physical(_)) = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        table
            .get(declared_id(&admitted.graph, admitted.metre))
            .expect("admitted metre"),
        &QuantityTarget::Exact,
        &owner,
    )
    .expect("same dimension") else {
        panic!("retention denial returns a physical stop");
    };
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "FR-007-AC-25")]
fn admitted_conversion_preserves_the_caller_cancellation_cause() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(100_i64)),
        declared_id(&admitted.graph, admitted.centimetre),
    );
    let owner = RequestOwner::cancelled(CancelCause::Deadline);
    let outcome = convert_quantity(
        table.resolve(&source).expect("admitted centimetre"),
        table
            .get(declared_id(&admitted.graph, admitted.metre))
            .expect("admitted metre"),
        &QuantityTarget::Exact,
        &owner,
    )
    .expect("same dimension");
    assert_eq!(
        outcome,
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Deadline,
        })
    );
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-007-AC-25")]
fn admitted_two_edge_conversion_denial_reports_the_second_edge() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(1_i64)),
        declared_id(&admitted.graph, admitted.kilometre),
    );
    let owner = RequestOwner::with_limits(ValueLimits {
        unit_edges: 1,
        ..support::request_owner::test_value_limits()
    });
    let Outcome::Stopped(Stop::ValueLimit {
        limit: LimitKind::UnitEdges,
        ..
    }) = convert_quantity(
        table.resolve(&source).expect("admitted kilometre"),
        table
            .get(declared_id(&admitted.graph, admitted.centimetre))
            .expect("admitted centimetre"),
        &QuantityTarget::Exact,
        &owner,
    )
    .expect("same dimension")
    else {
        panic!("second edge exceeds the named unit-edge bound");
    };
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-275-AC-23")]
fn admitted_compound_to_declared_handoff_survives_second_conversion() {
    let admitted = admitted_units();
    let mut table = unit_table(&admitted.graph);
    let compound = compound_unit(
        &admitted.graph,
        &[(admitted.metre.clone(), Integer::from(2_i64))],
    )
    .expect("admitted metre forms square metres");
    let insertion_owner = request_owner();
    let compound_id = table
        .insert(
            QuantityUnit::Compound(compound),
            &insertion_owner.bounds,
            &insertion_owner.workspace,
        )
        .expect("compound identity insertion completes")
        .expect("compound identity is bounded");
    let source = Quantity::new(integer_rational(Integer::from(4_i64)), compound_id.clone());
    assert_ne!(
        compound_id,
        declared_id(&admitted.graph, admitted.square_metre.clone())
    );
    let first_owner = request_owner();
    let Outcome::Completed(first) = convert_quantity(
        table.resolve(&source).expect("formed compound unit"),
        table
            .get(declared_id(&admitted.graph, admitted.square_metre.clone()))
            .expect("admitted area root"),
        &QuantityTarget::Exact,
        &first_owner,
    )
    .expect("same normalized dimension") else {
        panic!("compound converts to declared area");
    };
    assert_eq!(
        first.value(),
        &ConvertedValue::Exact(integer_rational(Integer::from(4_i64)))
    );
    let handoff_owner = request_owner();
    let (second_source, identified) = first
        .identified_quantity(
            Limits::new(16_777_216),
            &handoff_owner.bounds,
            &handoff_owner.workspace,
        )
        .expect("identity handoff completes")
        .expect("exact result is a quantity");
    assert_eq!(second_source.unit(), &identified.id());
    assert_eq!(
        second_source.unit(),
        &declared_id(&admitted.graph, admitted.square_metre)
    );
    let Outcome::Completed(second) = convert_quantity(
        table.resolve(&second_source).expect("declared area unit"),
        table.get(compound_id).expect("formed compound target"),
        &QuantityTarget::Exact,
        &request_owner(),
    )
    .expect("same normalized dimension") else {
        panic!("declared area converts back to compound unit");
    };
    assert_eq!(
        second.value(),
        &ConvertedValue::Exact(integer_rational(Integer::from(4_i64)))
    );
}

#[test]
#[trace("IT-016-SC-05", "TC-096", "IT-016-SC-02", "TC-201", "FR-275-AC-23")]
fn admitted_nonexact_conversion_refuses_quantity_handoff() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let source = Quantity::new(
        integer_rational(Integer::from(1_i64)),
        declared_id(&admitted.graph, admitted.metre.clone()),
    );
    let request_owner = request_owner();
    let Outcome::Completed(converted) = convert_quantity(
        table.resolve(&source).expect("admitted metre"),
        table
            .get(declared_id(&admitted.graph, admitted.metre))
            .expect("same admitted metre"),
        &QuantityTarget::Integer {
            domain: IntegerInterval::construct(
                Integer::from(0_i64),
                Integer::from(10_i64),
                &request_owner.bounds,
                &request_owner.workspace,
            )
            .expect("integer target interval is admitted"),
            rounding: RoundingMode::Exact,
        },
        &request_owner,
    )
    .expect("same dimension") else {
        panic!("integer conversion completes");
    };
    assert_eq!(
        converted.identified_quantity(
            Limits::new(16_777_216),
            &request_owner.bounds,
            &request_owner.workspace,
        ),
        Ok(Err(HandoffRefusal::NotExact))
    );
}

#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-02",
    "TC-032",
    "FR-011-AC-2",
    "FR-011-AC-4"
)]
fn admitted_unit_identity_read_precedes_other_denials_and_zero_stops() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let unit = declared_id(&admitted.graph, admitted.metre);
    let one = Quantity::new(integer_rational(Integer::from(5_i64)), unit.clone());
    let zero = Quantity::new(integer_rational(Integer::from(0_i64)), unit);
    let denied = RequestOwner::with_limits(ValueLimits {
        integer_bits: 0,
        value_occurrences: 0,
        ..support::request_owner::test_value_limits()
    });
    let Outcome::Stopped(Stop::ValueLimit {
        limit: LimitKind::IntegerBits,
        ..
    }) = evaluate_quantity(
        QuantityOperation::Add(
            table.resolve(&one).expect("admitted unit"),
            table.resolve(&one).expect("admitted unit"),
        ),
        &denied,
    )
    .expect("well typed")
    else {
        panic!("identity read is stopped by the integer-size bound");
    };

    let outcome = evaluate_quantity(
        QuantityOperation::Divide(
            table.resolve(&one).expect("admitted unit"),
            table.resolve(&zero).expect("admitted unit"),
        ),
        &request_owner(),
    )
    .expect("same unit");
    assert_eq!(
        outcome,
        Outcome::Stopped(Stop::Semantic(filament_exact::SemanticStop::Undefined(
            Undefined::DivisionByZero
        )))
    );
    let negative = Integer::from(-1_i64);
    let outcome = evaluate_quantity(
        QuantityOperation::Power(table.resolve(&zero).expect("admitted unit"), &negative),
        &request_owner(),
    )
    .expect("same unit");
    assert_eq!(
        outcome,
        Outcome::Stopped(Stop::Semantic(filament_exact::SemanticStop::Undefined(
            Undefined::DivisionByZero
        )))
    );
}

#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-02",
    "TC-034",
    "FR-007-AC-16",
    "FR-007-AC-17"
)]
fn admitted_affine_power_refuses_and_distinct_length_units_combine_canonically() {
    let admitted = admitted_units();
    let table = unit_table(&admitted.graph);
    let celsius = Quantity::new(
        integer_rational(Integer::from(1_i64)),
        declared_id(&admitted.graph, admitted.celsius),
    );
    for exponent in [0_i64, -1] {
        let exponent = Integer::from(exponent);
        let mut refused_owner = request_owner();
        assert_eq!(
            evaluate_quantity(
                QuantityOperation::Power(
                    table.resolve(&celsius).expect("admitted Celsius"),
                    &exponent,
                ),
                &refused_owner,
            ),
            Err(QuantityRefusal::IllTyped(filament_exact::IllTyped {
                cause: IllTypedCause::AffineUnitArithmetic,
            }))
        );
    }

    let metre = Quantity::new(
        integer_rational(Integer::from(2_i64)),
        declared_id(&admitted.graph, admitted.metre.clone()),
    );
    let centimetre = Quantity::new(
        integer_rational(Integer::from(50_i64)),
        declared_id(&admitted.graph, admitted.centimetre),
    );
    let Outcome::Completed(product) = evaluate_quantity(
        QuantityOperation::Multiply(
            table.resolve(&metre).expect("admitted metre"),
            table.resolve(&centimetre).expect("admitted centimetre"),
        ),
        &request_owner(),
    )
    .expect("non-affine multiplication") else {
        panic!("distinct length units multiply exactly");
    };
    assert_eq!(product.magnitude(), &integer_rational(Integer::from(1_i64)));
    let expected_unit = compound_id(
        &compound_unit(&admitted.graph, &[(admitted.metre, Integer::from(2_i64))])
            .expect("metre squared is canonical"),
    );
    assert_eq!(product.unit(), &expected_unit);

    let Outcome::Completed(quotient) = evaluate_quantity(
        QuantityOperation::Divide(
            table.resolve(&metre).expect("admitted metre"),
            table.resolve(&centimetre).expect("admitted centimetre"),
        ),
        &request_owner(),
    )
    .expect("non-affine division") else {
        panic!("distinct length units divide exactly");
    };
    assert_eq!(
        quotient.magnitude(),
        &integer_rational(Integer::from(4_i64))
    );
    let dimensionless =
        compound_id(&compound_unit(&admitted.graph, &[]).expect("dimensionless compound unit"));
    assert_eq!(quotient.unit(), &dimensionless);
}

/// The malformed operation varies after admission. Every term key still came
/// from a real source declaration that IR accepted.
#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-01",
    "TC-033",
    "FR-012-AC-4",
    "FR-011-AC-7"
)]
fn admitted_dimension_keys_expose_first_typed_term_cause() {
    let package = admitted();
    let length = admitted_key(package, &declaration_id(package, "Length"));
    let time = admitted_key(package, &declaration_id(package, "Time"));
    let ascending = if length < time {
        [length, time]
    } else {
        [time, length]
    };
    let checked = |terms| DimensionNode::checked(terms, NominalDeclaration::default());
    assert_eq!(
        checked(vec![
            (ascending[1].clone(), Integer::from(1_i64)),
            (ascending[0].clone(), Integer::from(0_i64)),
            (ascending[0].clone(), Integer::from(1_i64)),
        ]),
        Err(SemanticGraphCause::ZeroExponent)
    );
    assert_eq!(
        checked(vec![
            (ascending[0].clone(), Integer::from(1_i64)),
            (ascending[0].clone(), Integer::from(1_i64)),
        ]),
        Err(SemanticGraphCause::DuplicateTerm)
    );
    assert_eq!(
        checked(vec![
            (ascending[1].clone(), Integer::from(1_i64)),
            (ascending[0].clone(), Integer::from(1_i64)),
        ]),
        Err(SemanticGraphCause::UnsortedTerms)
    );

    let area = admitted_key(package, &declaration_id(package, "Area"));
    let length = admitted_key(package, &declaration_id(package, "Length"));
    let time = admitted_key(package, &declaration_id(package, "Time"));
    let dimensions = BTreeMap::from([
        (length.clone(), checked(Vec::new()).expect("base length")),
        (
            area.clone(),
            checked(vec![(length, Integer::from(2_i64))]).expect("derived area"),
        ),
        (
            time,
            checked(vec![(area, Integer::from(1_i64))]).expect("per-node valid term"),
        ),
    ]);
    assert_eq!(
        unit_graph_cause(&dimensions, &BTreeMap::new()),
        SemanticGraphCause::NonBaseDimensionTerm
    );
}

/// The graph's malformed edges are varied after the producer and reader have
/// admitted the keys. Distinct keys always designate real source declarations.
#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-01",
    "TC-033",
    "FR-012-AC-4",
    "FR-011-AC-7"
)]
fn admitted_unit_keys_expose_first_typed_edge_and_topology_cause() {
    let package = admitted();
    let length = admitted_key(package, &declaration_id(package, "Length"));
    let time = admitted_key(package, &declaration_id(package, "Time"));
    let metre = admitted_key(package, &declaration_id(package, "m"));
    let centimetre = admitted_key(package, &declaration_id(package, "cm"));
    let kilometre = admitted_key(package, &declaration_id(package, "km"));
    let second = admitted_key(package, &declaration_id(package, "s"));
    let ratio = |value: i64| integer_rational(Integer::from(value));
    let unit = |dimension: NodeKey, target: Option<NodeKey>, scale, offset| {
        UnitNode::checked(
            dimension,
            target,
            ratio(scale),
            ratio(offset),
            NominalDeclaration::default(),
        )
        .expect("the per-node edge shape admits")
    };
    assert_eq!(
        UnitNode::checked(
            length.clone(),
            None,
            ratio(0),
            ratio(5),
            NominalDeclaration::default(),
        ),
        Err(SemanticGraphCause::ZeroScale)
    );
    assert_eq!(
        UnitNode::checked(
            length.clone(),
            None,
            ratio(2),
            ratio(0),
            NominalDeclaration::default(),
        ),
        Err(SemanticGraphCause::NonIdentityRoot)
    );
    let base = |key: NodeKey| {
        BTreeMap::from([(
            key,
            DimensionNode::checked(Vec::new(), NominalDeclaration::default())
                .expect("base dimension"),
        )])
    };
    let length_only = base(length.clone());
    let two_dimensions = BTreeMap::from([
        (
            length.clone(),
            DimensionNode::checked(Vec::new(), NominalDeclaration::default()).expect("length"),
        ),
        (
            time.clone(),
            DimensionNode::checked(Vec::new(), NominalDeclaration::default()).expect("time"),
        ),
    ]);
    let cases = [
        (
            &length_only,
            BTreeMap::from([(second.clone(), unit(time.clone(), None, 1, 0))]),
            SemanticGraphCause::UnknownDimension,
        ),
        (
            &length_only,
            BTreeMap::from([
                (metre.clone(), unit(length.clone(), None, 1, 0)),
                (
                    centimetre.clone(),
                    unit(length.clone(), Some(kilometre.clone()), 1, 0),
                ),
            ]),
            SemanticGraphCause::UnknownTarget,
        ),
        (
            &two_dimensions,
            BTreeMap::from([
                (metre.clone(), unit(length.clone(), None, 1, 0)),
                (
                    second.clone(),
                    unit(time.clone(), Some(metre.clone()), 1, 0),
                ),
            ]),
            SemanticGraphCause::CrossDimensionTarget,
        ),
        (
            &length_only,
            BTreeMap::from([
                (
                    metre.clone(),
                    unit(length.clone(), Some(centimetre.clone()), 1, 0),
                ),
                (
                    centimetre.clone(),
                    unit(length.clone(), Some(metre.clone()), 1, 0),
                ),
            ]),
            SemanticGraphCause::MissingRoot,
        ),
        (
            &length_only,
            BTreeMap::from([
                (metre.clone(), unit(length.clone(), None, 1, 0)),
                (centimetre.clone(), unit(length.clone(), None, 1, 0)),
            ]),
            SemanticGraphCause::DuplicateRoot,
        ),
        (
            &length_only,
            BTreeMap::from([
                (metre, unit(length.clone(), None, 1, 0)),
                (
                    centimetre.clone(),
                    unit(length.clone(), Some(kilometre.clone()), 1, 0),
                ),
                (kilometre, unit(length, Some(centimetre), 1, 0)),
            ]),
            SemanticGraphCause::TargetCycle,
        ),
    ];
    for (dimensions, units, cause) in cases {
        assert_eq!(unit_graph_cause(dimensions, &units), cause);
    }
    // `DuplicateNode` is not representable: the graph accepts a BTreeMap
    // keyed by the exact admitted NodeKey, so duplicate insertion replaces.
}
