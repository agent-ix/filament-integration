// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-016-SC-03: checked equality uses a FSL-emitted composite declaration.

#[path = "support/producer_origin.rs"]
mod producer_origin_support;
mod support;

use std::{fs, sync::OnceLock};

use filament_contract_ir::{
    CheckedNodeOwner, CheckedPackageV2, CheckedSemanticNodeV2, CheckedTerm,
};
use filament_exact::{
    Cancel, CheckedInvariantCause, CollectionKind, CollectionType, EffectiveId, EnumMember,
    FieldValue, FloatType, IeeeWidth, IllTypedCause, Integer, NodeKey, ObjectId, ObjectReference,
    OriginalDeclarationKey, Outcome, Presence, Refusal, Stop, UniverseId, Value, ValueLimits,
    ValueType, VariantId,
};
use filament_semantic_value::declaration::{
    CheckedEquality, CompositeDeclaration, CompositeShape, EqualityOperand, EqualityOperator,
    FieldDeclaration, TypeEnvironment, TypeEnvironmentLimits,
};
use filament_semantic_value::enumeration::EnumMemberIndex;
use fsl_foundation::node_wire::node_key_from_json;
use ix_trace_rs::trace;
use serde_json::Value as JsonValue;

const SOURCE_PATH: &str = "program.native";
const SOURCE_BODY: &str = "\
    enum Phase { OPEN, SHUT }\n\
    record Six {\n\
      field0: Integer; field1: Integer; field2: Integer;\n\
      field3: Integer; field4: Integer; field5: Integer?;\n\
    }\n\
    record Other {\n\
      field0: Integer; field1: Integer; field2: Integer;\n\
      field3: Integer; field4: Integer; field5: Integer?;\n\
    }\n\
    function keep_six using v(x: Six): Six pure { x }\n\
    function keep_other using v(x: Other): Other pure { x }\n";

const MODEL_IDENTITY: &str = "acme/orders";

fn model_document_path() -> std::path::PathBuf {
    support::fsl_root().join("tests/fixtures/spine-model.semantic-ir.json")
}

fn model_document() -> Vec<u8> {
    fs::read(model_document_path()).expect("read FSL's authoritative model document")
}

fn source() -> String {
    format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         model M = \"{MODEL_IDENTITY}\";\n\
         {SOURCE_BODY}\n\
         function keep_widget using v(x: M::Widget): M::Widget pure {{ x }}\n\
         function keep_gadget using v(x: M::Gadget): M::Gadget pure {{ x }}\n\
         function keep_rock using v(x: M::Rock): M::Rock pure {{ x }}\n",
    )
}

const LIMITS: ValueLimits = ValueLimits {
    integer_bits: 100,
    decimal_digits: 100,
    scale_expansion: 100,
    text_input_bytes: 100,
    text_scalars: 100,
    normalized_scalars: 100,
    unit_edges: 100,
    value_occurrences: 100,
};

fn request_owner() -> support::request_owner::RequestOwner {
    support::request_owner::RequestOwner::with_limits(LIMITS)
}

fn admitted() -> &'static CheckedPackageV2 {
    static PACKAGE: OnceLock<CheckedPackageV2> = OnceLock::new();
    PACKAGE.get_or_init(|| {
        let model_path = model_document_path();
        let source = source();
        producer_origin_support::emit_and_read_checked_v2(
            producer_origin_support::CheckedProducerRequest {
                source_path: SOURCE_PATH,
                source: &source,
                package_name: "agent-ix/it-016-equality",
                models: &[producer_origin_support::ModelInput {
                    identity: MODEL_IDENTITY,
                    path: &model_path,
                }],
                execution_points: None,
            },
        )
    })
}

fn admitted_declaration_key(name: &str) -> NodeKey {
    let node = admitted_declaration(name);
    let structural = admitted()
        .structural_key(&node.node_id)
        .expect("admitted structural key");
    let wire = serde_json::to_value(structural).expect("admitted structural key serializes");
    node_key_from_json(&wire).expect("admitted structural ID is a NodeKey")
}

fn admitted_declaration(name: &str) -> &CheckedSemanticNodeV2 {
    let matches: Vec<_> = admitted()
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
    node
}

fn admitted_model_type(name: &str) -> (NodeKey, EffectiveId) {
    let original = format!("ix://{MODEL_IDENTITY}/{name}");
    let matches: Vec<_> = admitted()
        .resolved_graph()
        .nodes
        .iter()
        .filter_map(|node| match &node.owner {
            Some(CheckedNodeOwner::Model {
                identity,
                node: owner_node,
            }) if &**identity == MODEL_IDENTITY && **owner_node == original => {
                Some((node, identity.as_ref(), owner_node.as_ref()))
            }
            _ => None,
        })
        .collect();
    let [(node, owner_identity, owner_node)] = matches.as_slice() else {
        panic!(
            "expected one IR-admitted {original} model type, found {}",
            matches.len()
        );
    };
    let structural = admitted()
        .structural_key(&node.node_id)
        .expect("admitted model structural key");
    let wire = serde_json::to_value(structural).expect("model structural key serializes");
    let key = node_key_from_json(&wire).expect("IR-admitted model node is a NodeKey");
    let effective = EffectiveId::new(
        None,
        OriginalDeclarationKey::new(*owner_identity, *owner_node),
    );
    (key, effective)
}

fn model_supertypes(name: &str) -> Vec<String> {
    let document: JsonValue =
        serde_json::from_slice(&model_document()).expect("FSL model document JSON");
    let identity = format!("ix://{MODEL_IDENTITY}/{name}");
    let matches: Vec<_> = document["types"]
        .as_array()
        .expect("FSL model type list")
        .iter()
        .filter(|entry| entry["identity"].as_str() == Some(identity.as_str()))
        .collect();
    let [entry] = matches.as_slice() else {
        panic!(
            "expected one FSL model type {identity}, found {}",
            matches.len()
        );
    };
    entry["supertypes"]
        .as_array()
        .expect("FSL model supertypes")
        .iter()
        .map(|value| value.as_str().expect("supertype identity").to_owned())
        .collect()
}

fn reference(universe: UniverseId, object_type: EffectiveId) -> Value {
    Value::Reference(ObjectReference::new(
        universe,
        object_type,
        ObjectId::new("shared-object").expect("authored nonempty object identity"),
    ))
}

fn record_shape() -> CompositeShape {
    CompositeShape::Record(
        (0..6)
            .map(|index| {
                FieldDeclaration::new(
                    format!("field{index}"),
                    ValueType::Integer,
                    if index == 5 {
                        Presence::Optional
                    } else {
                        Presence::Required
                    },
                )
            })
            .collect(),
    )
}

fn checked_equality() -> (TypeEnvironment, CheckedEquality, NodeKey) {
    let owner = request_owner();
    let key = admitted_declaration_key("Six");
    let inner = CollectionType::new(
        CollectionKind::Sequence,
        ValueType::Composite(key.clone()),
        None,
    );
    let inner = ValueType::collection(inner, &owner.bounds, &owner.workspace)
        .expect("nested inner type is admitted");
    let outer = CollectionType::new(CollectionKind::Sequence, inner, None);
    let nested = ValueType::collection(outer, &owner.bounds, &owner.workspace)
        .expect("nested outer type is admitted");
    let declaration = CompositeDeclaration::new(key.clone(), "Six", record_shape());
    let types = TypeEnvironment::bounded(
        [declaration],
        [],
        TypeEnvironmentLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted record shape");
    let checked = types
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::typed(nested.clone()),
            EqualityOperand::typed(nested),
            &EnumMemberIndex::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("matching admitted static types");
    (types, checked, key)
}

fn operand(
    types: &TypeEnvironment,
    key: NodeKey,
    first: i128,
    owner: &support::request_owner::RequestOwner,
) -> Value {
    let inner_type = CollectionType::new(
        CollectionKind::Sequence,
        ValueType::Composite(key.clone()),
        None,
    );
    let inner_value_type =
        ValueType::collection(inner_type.clone(), &owner.bounds, &owner.workspace)
            .expect("inner sequence type is admitted");
    let outer_type = CollectionType::new(CollectionKind::Sequence, inner_value_type, None);
    const FIELD_NAMES: [&str; 6] = ["field0", "field1", "field2", "field3", "field4", "field5"];
    let inner = (0..2)
        .map(|composite_index| {
            let fields = (0..6)
                .filter(|field_index| composite_index == 0 || *field_index != 5)
                .map(|field_index| {
                    let number = if composite_index == 0 && field_index == 0 {
                        first
                    } else {
                        i128::from(composite_index * 6 + field_index)
                    };
                    (
                        FIELD_NAMES[field_index as usize],
                        FieldValue::Present(Value::Integer(Integer::from(number))),
                    )
                })
                .collect::<Vec<_>>();
            let composite = types
                .record(key.clone(), fields, &owner.bounds, &owner.workspace)
                .expect("admitted record fields");
            filament_exact::form_collection(
                &inner_type,
                vec![composite],
                &owner.bounds,
                &owner.workspace,
            )
            .completed()
            .expect("inner collection completes")
        })
        .collect();
    filament_exact::form_collection(&outer_type, inner, &owner.bounds, &owner.workspace)
        .completed()
        .expect("outer collection completes")
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_equality_plan_and_mismatches_remain_typed() {
    let (types, _, key) = checked_equality();
    let owner = request_owner();
    let value = operand(&types, key, 0, &owner);
    filament_exact::plan_equality(&value, &value).expect("well formed pair plan");
    let (_, widget_type) = admitted_model_type("Widget");
    let (widget_root, _) = admitted_model_type("Widget");
    let widget = reference(UniverseId::new(widget_root), widget_type.clone());
    let collection = |kind| {
        let ty = CollectionType::new(kind, ValueType::Reference(widget_type.clone()), None);
        filament_exact::form_collection(&ty, vec![], &owner.bounds, &owner.workspace)
            .completed()
            .expect("collection construction completes")
    };
    assert_eq!(
        filament_exact::plan_equality(
            &collection(CollectionKind::Sequence),
            &collection(CollectionKind::Set)
        ),
        Err(Refusal::CheckedInvariant {
            cause: CheckedInvariantCause::CollectionKindMismatch
        })
    );
    assert_eq!(
        filament_exact::plan_equality(&widget, &Value::Integer(Integer::one())),
        Err(Refusal::CheckedInvariant {
            cause: CheckedInvariantCause::ValueKindMismatch
        })
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-025", "TC-026", "FR-008-AC-6")]
fn admitted_reference_identity_uses_exact_supplied_triple() {
    let (widget_root, widget_type) = admitted_model_type("Widget");
    let (rock_root, _) = admitted_model_type("Rock");
    let (_, gadget_type) = admitted_model_type("Gadget");
    let universe = UniverseId::new(widget_root);
    let object = ObjectId::new("shared-object").expect("authored object ID");
    let first = ObjectReference::new(universe.clone(), widget_type.clone(), object.clone());
    assert_eq!(first.universe(), &universe);
    assert_eq!(first.object_type(), &widget_type);
    assert_eq!(first.object(), &object);
    assert_eq!(
        first,
        ObjectReference::new(universe.clone(), widget_type.clone(), object.clone())
    );
    assert_ne!(
        first,
        ObjectReference::new(universe.clone(), gadget_type, object.clone())
    );
    assert_ne!(
        first,
        ObjectReference::new(
            universe.clone(),
            widget_type.clone(),
            ObjectId::new("other-object").expect("object ID")
        )
    );
    assert_ne!(
        first,
        ObjectReference::new(UniverseId::new(rock_root), widget_type, object)
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_static_check_rejects_nested_ieee() {
    let owner = request_owner();
    let key = admitted_declaration_key("Six");
    let types = TypeEnvironment::bounded(
        [CompositeDeclaration::new(key, "Six", record_shape())],
        [],
        TypeEnvironmentLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted record shape");
    let nested_ieee = ValueType::collection(CollectionType::new(
        CollectionKind::Sequence,
        ValueType::Float(FloatType::exact(IeeeWidth::Binary64)),
        None,
    ));
    let refusal = types
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::typed(nested_ieee.clone()),
            EqualityOperand::typed(nested_ieee),
            &EnumMemberIndex::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect_err("nested IEEE is equality-ineligible");
    assert_eq!(refusal.cause, IllTypedCause::OperatorIneligible);
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_equality_preserves_caller_cancellation() {
    let (types, checked, key) = checked_equality();
    let value_owner = request_owner();
    let value = operand(&types, key, 0, &value_owner);
    let owner =
        support::request_owner::RequestOwner::cancelled(filament_exact::CancelCause::Deadline);
    assert_eq!(
        checked.evaluate(&types, &value, &value, &owner.bounds, &owner.workspace),
        Outcome::Stopped(Stop::Cancelled {
            cause: filament_exact::CancelCause::Deadline,
        })
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_checked_equality_rejects_wrong_operand() {
    let (types, checked, key) = checked_equality();
    let owner = request_owner();
    let left = operand(&types, key, 0, &owner);
    let wrong_right = Value::Integer(Integer::one());
    assert_eq!(
        checked.evaluate(&types, &left, &wrong_right, &owner.bounds, &owner.workspace),
        Outcome::Refused(Refusal::CheckedInvariant {
            cause: CheckedInvariantCause::EqualityOperandSourceNotAdmitted
        })
    );
}

/// Trace: IT-016-SC-03, TC-096, TC-203, FR-277-AC-1, FR-277-AC-2.
#[test]
#[trace(
    "IT-016-SC-05",
    "IT-016-SC-03",
    "TC-096",
    "TC-203",
    "FR-277-AC-1",
    "FR-277-AC-2"
)]
fn admitted_record_equality_preserves_nested_semantics() {
    let (types, checked, key) = checked_equality();
    let value_owner = request_owner();
    let left = operand(&types, key.clone(), 0, &value_owner);
    let equal_right = operand(&types, key.clone(), 0, &value_owner);
    let unequal_right = operand(&types, key, 99, &value_owner);
    assert_eq!(left.occ(), Integer::from(16_u64));
    for (right, expected) in [(&equal_right, true), (&unequal_right, false)] {
        let owner = request_owner();
        assert!(matches!(
            checked.evaluate(&types, &left, right, &owner.bounds, &owner.workspace),
            Outcome::Completed(value) if value == expected
        ));
    }
}

/// Trace: IT-016-SC-03, TC-096, TC-203, FR-277-AC-3.
#[test]
#[trace("IT-016-SC-05", "IT-016-SC-03", "TC-096", "TC-203", "FR-277-AC-3")]
fn denied_workspace_and_deadline_stop_keep_equality_unsettled() {
    let (types, checked, key) = checked_equality();
    let value_owner = request_owner();
    let value = operand(&types, key, 0, &value_owner);
    let starved = support::request_owner::RequestOwner::with_cancel(LIMITS, Cancel::new(), 1);
    assert!(matches!(
        checked.evaluate(&types, &value, &value, &starved.bounds, &starved.workspace),
        Outcome::Stopped(Stop::Physical(_))
    ));
    let deadline =
        support::request_owner::RequestOwner::cancelled(filament_exact::CancelCause::Deadline);
    assert_eq!(
        checked.evaluate(
            &types,
            &value,
            &value,
            &deadline.bounds,
            &deadline.workspace
        ),
        Outcome::Stopped(Stop::Cancelled {
            cause: filament_exact::CancelCause::Deadline,
        })
    );
}

/// Trace: IT-016-SC-03, TC-096, TC-203, FR-277-AC-4.
#[test]
#[trace("IT-016-SC-05", "IT-016-SC-03", "TC-096", "TC-203", "FR-277-AC-4")]
fn distinct_admitted_static_composite_types_refuse_before_evaluation() {
    let owner = request_owner();
    let first = admitted_declaration_key("Six");
    let second = admitted_declaration_key("Other");
    assert_ne!(first, second);
    let shape = record_shape();
    let types = TypeEnvironment::bounded(
        [
            CompositeDeclaration::new(first.clone(), "First", shape.clone()),
            CompositeDeclaration::new(second.clone(), "Second", shape),
        ],
        [],
        TypeEnvironmentLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("distinct admitted declarations");
    let refusal = types
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::typed(ValueType::Composite(first)),
            EqualityOperand::typed(ValueType::Composite(second)),
            &EnumMemberIndex::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect_err("distinct static composite types refuse");
    assert_eq!(refusal.cause, IllTypedCause::TypeMismatch);
}

/// Trace: IT-016-SC-03, TC-096, TC-026, FR-008-AC-5.
#[test]
#[trace("IT-016-SC-05", "IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_composites_with_different_declarations_compare_unequal() {
    let owner = request_owner();
    let first = admitted_declaration_key("Six");
    let second = admitted_declaration_key("Other");
    let types = TypeEnvironment::bounded(
        [
            CompositeDeclaration::new(first.clone(), "Six", record_shape()),
            CompositeDeclaration::new(second.clone(), "Other", record_shape()),
        ],
        [],
        TypeEnvironmentLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("the two FSL-admitted record declarations are distinct");
    let fields = || {
        (0..6)
            .map(|index| {
                (
                    ["field0", "field1", "field2", "field3", "field4", "field5"][index],
                    FieldValue::Present(Value::Integer(Integer::from(index))),
                )
            })
            .collect()
    };
    let left = types
        .record(first, fields(), &owner.bounds, &owner.workspace)
        .expect("first record");
    let right = types
        .record(second, fields(), &owner.bounds, &owner.workspace)
        .expect("second record");
    assert!(matches!(
        filament_exact::planned_equality(&left, &right, &owner.bounds, &owner.workspace),
        Outcome::Completed(false)
    ));
}

/// Trace: IT-016-SC-03, TC-096, TC-026, FR-008-AC-5.
#[test]
#[trace("IT-016-SC-05", "IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_enum_cases_compare_by_variant_identity() {
    let phase = admitted_declaration("Phase");
    let CheckedTerm::NominalBody(body) = &phase.body else {
        panic!("admitted Phase has an enum body: {:?}", phase.body);
    };
    let (ordered, cases) = body.enum_details().expect("Phase is an admitted enum");
    assert!(!ordered);
    assert_eq!(
        cases
            .iter()
            .map(|case| case.as_ref())
            .collect::<Vec<&str>>(),
        ["OPEN", "SHUT"]
    );
    let owner = admitted_declaration_key("Phase");
    let open = VariantId::new(owner.clone(), cases[0].to_string())
        .expect("admitted OPEN case is nonempty");
    let shut = VariantId::new(owner, cases[1].to_string()).expect("admitted SHUT case is nonempty");
    assert_ne!(open, shut);
    let first = Value::Enum(EnumMember::new(open.clone(), 0));
    let same_variant = Value::Enum(EnumMember::new(open, 1));
    let different_variant = Value::Enum(EnumMember::new(shut, 1));
    let owner = request_owner();
    assert!(matches!(
        filament_exact::planned_equality(&first, &same_variant, &owner.bounds, &owner.workspace),
        Outcome::Completed(true)
    ));
    let owner = request_owner();
    assert!(matches!(
        filament_exact::planned_equality(
            &first,
            &different_variant,
            &owner.bounds,
            &owner.workspace
        ),
        Outcome::Completed(false)
    ));
}

/// Trace: IT-016-SC-03, TC-096, TC-025, TC-026, FR-008-AC-5, FR-008-AC-6.
#[test]
#[trace(
    "IT-016-SC-05",
    "IT-016-SC-03",
    "TC-096",
    "TC-025",
    "TC-026",
    "FR-008-AC-5",
    "FR-008-AC-6"
)]
fn admitted_model_roots_set_the_reference_universe_and_distinct_owner_result() {
    assert!(model_supertypes("Widget").is_empty());
    assert!(model_supertypes("Rock").is_empty());
    assert_eq!(
        model_supertypes("Gadget"),
        [format!("ix://{MODEL_IDENTITY}/Widget")]
    );
    let (widget_root, widget_type) = admitted_model_type("Widget");
    let (rock_root, _) = admitted_model_type("Rock");
    let (_, gadget_type) = admitted_model_type("Gadget");
    assert_ne!(widget_root, rock_root);
    assert_ne!(widget_type, gadget_type);
    let widget_universe = UniverseId::new(widget_root);
    let rock_universe = UniverseId::new(rock_root);
    let retained = reference(widget_universe.clone(), widget_type.clone());
    let same = reference(widget_universe.clone(), widget_type.clone());
    let distinct_owner = reference(widget_universe.clone(), gadget_type);
    // The operation supplies Rock's admitted universe for Widget's admitted
    // type. The malformed triple is made after both identities are admitted.
    let foreign = reference(rock_universe.clone(), widget_type.clone());

    let owner = request_owner();
    assert!(matches!(
        filament_exact::planned_equality(&retained, &same, &owner.bounds, &owner.workspace),
        Outcome::Completed(true)
    ));
    let owner = request_owner();
    assert!(matches!(
        filament_exact::planned_equality(
            &retained,
            &distinct_owner,
            &owner.bounds,
            &owner.workspace
        ),
        Outcome::Completed(false)
    ));

    assert!(matches!(
        filament_exact::plan_equality(&retained, &foreign),
        Err(Refusal::ForeignReference { required, supplied })
            if required == widget_universe && supplied == rock_universe
    ));
    let collection_type =
        CollectionType::new(CollectionKind::Set, ValueType::Reference(widget_type), None);
    let owner = request_owner();
    assert!(matches!(
        filament_exact::form_collection(
            &collection_type,
            vec![retained, foreign],
            &owner.bounds,
            &owner.workspace,
        ),
        Ok(Outcome::Refused(Refusal::ForeignReference { required, supplied }))
            if required == widget_universe && supplied == rock_universe
    ));
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-025", "TC-026", "FR-008-AC-5")]
fn admitted_membership_foreign_reference_names_retained_member_first() {
    let (widget_root, widget_type) = admitted_model_type("Widget");
    let (rock_root, _) = admitted_model_type("Rock");
    let retained_universe = UniverseId::new(widget_root);
    let candidate_universe = UniverseId::new(rock_root);
    let retained = reference(retained_universe.clone(), widget_type.clone());
    let candidate = reference(candidate_universe.clone(), widget_type);
    let owner = request_owner();
    assert_eq!(
        filament_exact::member_equal(&candidate, &retained, &owner.bounds, &owner.workspace),
        Outcome::Refused(Refusal::ForeignReference {
            required: retained_universe,
            supplied: candidate_universe,
        })
    );
}

/// Trace: IT-016-SC-03, TC-096, TC-203, FR-277-AC-5.
#[test]
#[trace("IT-016-SC-05", "IT-016-SC-03", "TC-096", "TC-203", "FR-277-AC-5")]
fn admitted_equality_stops_at_the_workspace_ceiling() {
    let (types, checked, key) = checked_equality();
    let values = request_owner();
    let value = operand(&types, key, 0, &values);
    let owner = support::request_owner::RequestOwner::with_cancel(LIMITS, Cancel::new(), 1);
    assert!(matches!(
        checked.evaluate(&types, &value, &value, &owner.bounds, &owner.workspace),
        Outcome::Stopped(Stop::Physical(_))
    ));
}

/// Trace: IT-016-SC-03, TC-096, TC-203, FR-277-AC-6.
#[test]
#[trace("IT-016-SC-05", "IT-016-SC-03", "TC-096", "TC-203", "FR-277-AC-6")]
fn admitted_equality_propagates_the_integer_value_limit() {
    let (types, checked, key) = checked_equality();
    let values = request_owner();
    let value = operand(&types, key, 0, &values);
    let limits = ValueLimits {
        integer_bits: 2,
        ..LIMITS
    };
    let owner = support::request_owner::RequestOwner::with_cancel(limits, Cancel::new(), u64::MAX);
    assert!(matches!(
        checked.evaluate(&types, &value, &value, &owner.bounds, &owner.workspace),
        Outcome::Stopped(Stop::ValueLimit {
            limit: filament_exact::LimitKind::IntegerBits,
            bound: 2,
            ..
        })
    ));
}
