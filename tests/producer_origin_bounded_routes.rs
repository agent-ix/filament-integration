// SPDX-License-Identifier: AGPL-3.0-or-later
//! Producer-origin Bounds, source Stop, lexical retry and deep equality controls.

#[path = "support/producer_origin.rs"]
mod producer_origin_support;
mod support;

use filament_contract_ir::{CheckedNodeOwner, CheckedPackageV2};
use filament_eval::FamilyOutcome;
use std::sync::OnceLock;

use filament_exact::{
    Cancel, CancelCause, CollectionKind, CollectionType, FieldValue, Integer, LimitKind, Outcome,
    Presence, Stop, Value, ValueLimits, ValueType,
};
use filament_semantic_value::{
    declaration::{
        CompositeDeclaration, CompositeShape, EqualityOperand, EqualityOperator, FieldDeclaration,
        TypeEnvironment, TypeEnvironmentLimits,
    },
    enumeration::EnumMemberIndex,
};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_semantics::model::object_environment::ObjectEnvironment;
use ix_trace_rs::trace;

const SOURCE_PATH: &str = "program.native";
const SOURCE: &str = "language \"ix:native\" edition \"1-draft\";\n\
profile v = \"filament.value.complete/v1\";\n\
record Leaf { amount: Integer; }\n\
function increment using v(x: Int[0,9]): Int[0,10] pure { x + 1 }\n\
function step using v(x: Int[0,9]): Int[0,10] pure { increment(x) }\n\
function equal4 using v(left: Sequence<Sequence<Sequence<Sequence<Leaf>>>>, right: Sequence<Sequence<Sequence<Sequence<Leaf>>>>): Boolean pure { left = right }\n";

fn producer_package() -> &'static CheckedPackageV2 {
    static PACKAGE: OnceLock<CheckedPackageV2> = OnceLock::new();
    PACKAGE.get_or_init(|| {
        producer_origin_support::emit_and_read_checked_v2(
            producer_origin_support::CheckedProducerRequest {
                source_path: SOURCE_PATH,
                source: SOURCE,
                package_name: "agent-ix/producer-origin-bounded-routes",
                models: &[],
                execution_points: None,
            },
        )
    })
}

fn checked_source() -> fsl_replay::spine::CheckedUnit {
    use fsl_replay::spine;

    let owner = support::request_owner::RequestOwner::new();
    let parsed = spine::parse(
        &spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("local", "source:program.native"),
            path: SOURCE_PATH,
            bytes: SOURCE.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("the same producer source parses");
    let models = spine::select(
        parsed.value(),
        &fsl_model_intake::ModelPackageInput::default(),
        fsl_semantics::model::accounting::ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("the same source model selection admits");
    spine::check(
        parsed.value(),
        spine::UnitCheckOptions::new(
            "agent-ix/producer-origin-bounded-routes".to_owned(),
            models.value(),
            &spine::DependencyInput::default(),
            spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .expect("the same producer source checks")
    .into_value()
}

fn declaration_key(package: &CheckedPackageV2, name: &str) -> filament_exact::NodeKey {
    let owner = support::request_owner::RequestOwner::new();
    let nodes = package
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
        .collect::<Vec<_>>();
    let [node] = nodes.as_slice() else {
        panic!("one producer-admitted declaration {name}");
    };
    assert!(matches!(
        &node.owner,
        Some(CheckedNodeOwner::Source { identity, .. })
            if identity.as_ref() == "source:program.native"
    ));
    let structural = package
        .structural_key(&node.node_id)
        .expect("source declaration has a structural key");
    let wire = serde_json::to_value(structural).expect("source structural key serializes");
    fsl_foundation::node_wire::node_key_from_json(&wire, &owner.bounds, &owner.workspace)
        .expect("source declaration key admits")
}

#[trace("FR-276", "TC-098")]
#[test]
fn source_stop_preserves_its_body_location_and_retry_starts_a_fresh_lexical_frame() {
    let admitted = producer_package();
    let increment_key = declaration_key(&admitted, "increment");
    let checked_source = checked_source();
    let checked = checked_source.package();

    let narrow_limits = ValueLimits {
        integer_bits: 2,
        ..support::request_owner::test_value_limits()
    };
    let narrow = support::request_owner::RequestOwner::with_limits(narrow_limits);
    let stopped = checked
        .call(
            &QualifiedName::unqualified("step".to_owned(), &narrow.bounds, &narrow.workspace)
                .unwrap(),
            vec![Value::Integer(Integer::from(3_u64))],
            &ObjectEnvironment::default(),
            &mut narrow.eval_context(),
        )
        .expect("checked source call is admitted before the integer bound stops it");
    assert!(matches!(
        &stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 2,
            ..
        }))
    ));
    let location = stopped
        .location
        .as_ref()
        .expect("a scalar Stop keeps its producer body location");
    assert!(matches!(
        &location.origin,
        filament_semantic_value::location::ExpressionOwner::Body { function, .. }
            if function == "increment"
    ));
    let stop_record = stopped
        .stop
        .as_ref()
        .expect("the typed Stop record is retained");
    let source_site = stop_record
        .location
        .as_ref()
        .expect("the stop names its original checked source node");
    let retry = support::request_owner::RequestOwner::new();
    let admitted_sites = admitted
        .resolved_graph()
        .nodes
        .iter()
        .filter_map(|node| admitted.structural_key(&node.node_id))
        .filter_map(|key| {
            let wire = serde_json::to_value(key).expect("producer structural key serializes");
            fsl_foundation::node_wire::node_key_from_json(&wire, &retry.bounds, &retry.workspace)
                .ok()
        })
        .collect::<Vec<_>>();
    assert!(admitted_sites.contains(source_site.node()));
    assert!(
        stop_record
            .frames
            .iter()
            .any(|frame| frame.callee.as_ref() == Some(&increment_key)),
        "the stop retains the nested increment invocation frame"
    );

    let completed = checked
        .call(
            &QualifiedName::unqualified("step".to_owned(), &retry.bounds, &retry.workspace)
                .unwrap(),
            vec![Value::Integer(Integer::from(3_u64))],
            &ObjectEnvironment::default(),
            &mut retry.eval_context(),
        )
        .expect("a fresh request can retry the same producer-owned function");
    assert!(matches!(
        completed.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value)))
            if value == Integer::from(4_u64)
    ));
    assert!(completed.location.is_none());
}

#[trace("FR-276", "TC-098")]
#[test]
fn producer_call_observes_cancel_cause_and_fresh_request_retries_same_lexical_call() {
    let checked_source = checked_source();
    let checked = checked_source.package();
    let cancelled = support::request_owner::RequestOwner::new();
    let name =
        QualifiedName::unqualified("step".to_owned(), &cancelled.bounds, &cancelled.workspace)
            .unwrap();
    cancelled.cancel.cancel(CancelCause::Requested);
    let stopped = checked
        .call(
            &name,
            vec![Value::Integer(Integer::from(3_u64))],
            &ObjectEnvironment::default(),
            &mut cancelled.eval_context(),
        )
        .expect("the producer-owned call reports a typed stop");
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Requested
        }))
    ));
    let location = stopped
        .location
        .as_ref()
        .expect("cancellation keeps the active producer source site");
    assert!(matches!(
        &location.origin,
        filament_semantic_value::location::ExpressionOwner::Body { function, .. }
            if function == "step" || function == "increment"
    ));

    let retry = support::request_owner::RequestOwner::new();
    let completed = checked
        .call(
            &name,
            vec![Value::Integer(Integer::from(3_u64))],
            &ObjectEnvironment::default(),
            &mut retry.eval_context(),
        )
        .expect("a new request can retry the lexical call");
    assert!(matches!(
        completed.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value)))
            if value == Integer::from(4_u64)
    ));
    assert!(completed.location.is_none());
}

fn depth_four_type(
    leaf: filament_exact::NodeKey,
    owner: &support::request_owner::RequestOwner,
) -> (TypeEnvironment, ValueType, Vec<ValueType>) {
    let declaration = CompositeDeclaration::new(
        leaf.clone(),
        "Leaf",
        CompositeShape::Record(vec![FieldDeclaration::new(
            "amount",
            ValueType::Integer,
            Presence::Required,
        )]),
    );
    let types = TypeEnvironment::bounded(
        [declaration],
        [],
        TypeEnvironmentLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("producer Leaf shape is canonical under the request owner");
    let mut current = ValueType::Composite(leaf);
    let mut layers = Vec::new();
    for _ in 0..4 {
        let collection = CollectionType::new(CollectionKind::Sequence, current, None);
        current = ValueType::collection(collection, &owner.bounds, &owner.workspace)
            .expect("one admitted sequence layer fits the request owner");
        layers.push(current);
        current = layers
            .last()
            .unwrap()
            .checked_copy(&owner.bounds, &owner.workspace)
            .expect("copy admitted sequence layer");
    }
    (types, current, layers)
}

fn nested_leaf(
    types: &TypeEnvironment,
    leaf: filament_exact::NodeKey,
    layers: &[ValueType],
    value: u64,
    owner: &support::request_owner::RequestOwner,
) -> Value {
    let mut current = types
        .record(
            leaf,
            vec![(
                "amount",
                FieldValue::Present(Value::Integer(Integer::from(value))),
            )],
            &owner.bounds,
            &owner.workspace,
        )
        .expect("Leaf is producer-admitted");
    for layer in layers {
        let ValueType::Collection(collection) = layer else {
            panic!("one sequence type layer");
        };
        current = filament_exact::form_collection(
            collection,
            vec![current],
            &owner.bounds,
            &owner.workspace,
        )
        .completed()
        .expect("nested sequence value admits under the request owner");
    }
    current
}

#[trace("FR-277", "TC-203")]
#[test]
fn depth_four_checked_equality_stops_on_workspace_and_cancellation_then_retries() {
    let package = producer_package();
    let leaf = declaration_key(&package, "Leaf");
    let owner = support::request_owner::RequestOwner::new();
    let (types, nested, layers) = depth_four_type(leaf.clone(), &owner);
    let checked = types
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::typed(
                nested
                    .checked_copy(&owner.bounds, &owner.workspace)
                    .expect("copy admitted depth-four type"),
            ),
            EqualityOperand::typed(nested),
            &EnumMemberIndex::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("four nested producer-owned collection types check");
    let left = nested_leaf(&types, leaf.clone(), &layers, 7, &owner);
    let right = nested_leaf(&types, leaf, &layers, 7, &owner);

    let starved = support::request_owner::RequestOwner::with_cancel(
        support::request_owner::test_value_limits(),
        Cancel::new(),
        1,
    );
    assert!(matches!(
        checked.evaluate(&types, &left, &right, &starved.bounds, &starved.workspace),
        Outcome::Stopped(filament_exact::Stop::Physical(_))
    ));

    let cancelled = support::request_owner::RequestOwner::cancelled(CancelCause::Deadline);
    assert_eq!(
        checked.evaluate(
            &types,
            &left,
            &right,
            &cancelled.bounds,
            &cancelled.workspace,
        ),
        Outcome::Stopped(filament_exact::Stop::Cancelled {
            cause: CancelCause::Deadline,
        })
    );

    let retry = support::request_owner::RequestOwner::new();
    assert_eq!(
        checked.evaluate(&types, &left, &right, &retry.bounds, &retry.workspace),
        Outcome::Completed(true)
    );
}
