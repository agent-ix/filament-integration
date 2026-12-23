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
    OriginalDeclarationKey, Outcome, Presence, Refusal, SemanticStop, Stop, UniverseId, Value,
    ValueLimits, ValueType, VariantId,
};
use filament_semantic_value::declaration::{
    CheckedEquality, CompositeDeclaration, CompositeShape, EqualityOperand, EqualityOperator,
    EqualitySchedule, FieldDeclaration, TypeEnvironment, TypeEnvironmentLimits,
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
    let owner = request_owner();
    let node = admitted_declaration(name);
    let structural = admitted()
        .structural_key(&node.node_id)
        .expect("admitted structural key");
    let wire = serde_json::to_value(structural).expect("admitted structural key serializes");
    node_key_from_json(&wire, &owner.bounds, &owner.workspace)
        .expect("admitted structural ID is a NodeKey")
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
    let owner = request_owner();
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
    let key = node_key_from_json(&wire, &owner.bounds, &owner.workspace)
        .expect("IR-admitted model node is a NodeKey");
    let original = OriginalDeclarationKey::construct(
        (*owner_identity).to_owned(),
        (*owner_node).to_owned(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted model identity parts");
    let effective = EffectiveId::construct(None, original, &owner.bounds, &owner.workspace)
        .expect("admitted effective model identity");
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

fn reference(
    universe: UniverseId,
    object_type: EffectiveId,
    owner: &support::request_owner::RequestOwner,
) -> Value {
    let object = ObjectId::construct("shared-object".to_owned(), &owner.bounds, &owner.workspace)
        .expect("authored nonempty object identity");
    Value::Reference(
        ObjectReference::construct(
            universe,
            object_type,
            object,
            &owner.bounds,
            &owner.workspace,
        )
        .expect("admitted reference triple"),
    )
}

fn universe(root: &NodeKey, owner: &support::request_owner::RequestOwner) -> UniverseId {
    UniverseId::construct(root.clone(), &owner.bounds, &owner.workspace)
        .expect("admitted reference universe")
}

fn effective(source: &EffectiveId, owner: &support::request_owner::RequestOwner) -> EffectiveId {
    source
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("copy admitted effective identity")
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
            EqualityOperand::typed(
                nested
                    .checked_copy(&owner.bounds, &owner.workspace)
                    .expect("copy admitted nested type"),
            ),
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
    let inner_value_type = ValueType::collection(
        inner_type
            .checked_copy(&owner.bounds, &owner.workspace)
            .expect("copy inner collection type"),
        &owner.bounds,
        &owner.workspace,
    )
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
                        i128::try_from(composite_index * 6 + field_index)
                            .expect("small source position fits i128")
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
    assert!(matches!(
        filament_exact::planned_equality(&value, &value, &owner.bounds, &owner.workspace),
        Outcome::Completed(true)
    ));
    let (_, widget_type) = admitted_model_type("Widget");
    let (widget_root, _) = admitted_model_type("Widget");
    let widget = reference(
        universe(&widget_root, &owner),
        effective(&widget_type, &owner),
        &owner,
    );
    let collection = |kind| {
        let ty = CollectionType::new(
            kind,
            ValueType::Reference(effective(&widget_type, &owner)),
            None,
        );
        filament_exact::form_collection(&ty, vec![], &owner.bounds, &owner.workspace)
            .completed()
            .expect("collection construction completes")
    };
    assert_eq!(
        filament_exact::planned_equality(
            &collection(CollectionKind::Sequence),
            &collection(CollectionKind::Set),
            &owner.bounds,
            &owner.workspace,
        ),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::CheckedInvariant {
                cause: CheckedInvariantCause::CollectionKindMismatch
            }
        )))
    );
    assert_eq!(
        filament_exact::planned_equality(
            &widget,
            &Value::Integer(Integer::one()),
            &owner.bounds,
            &owner.workspace
        ),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::CheckedInvariant {
                cause: CheckedInvariantCause::ValueKindMismatch
            }
        )))
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-025", "TC-026", "FR-008-AC-6")]
fn admitted_reference_identity_uses_exact_supplied_triple() {
    let (widget_root, widget_type) = admitted_model_type("Widget");
    let (rock_root, _) = admitted_model_type("Rock");
    let (_, gadget_type) = admitted_model_type("Gadget");
    let owner = request_owner();
    let widget_universe = universe(&widget_root, &owner);
    let object = ObjectId::construct("shared-object".to_owned(), &owner.bounds, &owner.workspace)
        .expect("authored object ID");
    let first = ObjectReference::construct(
        universe(&widget_root, &owner),
        effective(&widget_type, &owner),
        ObjectId::construct("shared-object".to_owned(), &owner.bounds, &owner.workspace).unwrap(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("admitted reference triple");
    assert_eq!(first.universe(), &widget_universe);
    assert_eq!(first.object_type(), &widget_type);
    assert_eq!(first.object().as_str(), object.as_str());
    assert_eq!(
        first,
        ObjectReference::construct(
            universe(&widget_root, &owner),
            effective(&widget_type, &owner),
            ObjectId::construct(object.as_str().to_owned(), &owner.bounds, &owner.workspace)
                .unwrap(),
            &owner.bounds,
            &owner.workspace
        )
        .unwrap()
    );
    assert_ne!(
        first,
        ObjectReference::construct(
            universe(&widget_root, &owner),
            gadget_type,
            ObjectId::construct(object.as_str().to_owned(), &owner.bounds, &owner.workspace)
                .unwrap(),
            &owner.bounds,
            &owner.workspace
        )
        .unwrap()
    );
    assert_ne!(
        first,
        ObjectReference::construct(
            universe(&widget_root, &owner),
            effective(&widget_type, &owner),
            ObjectId::construct("other-object".to_owned(), &owner.bounds, &owner.workspace)
                .unwrap(),
            &owner.bounds,
            &owner.workspace
        )
        .unwrap()
    );
    assert_ne!(
        first,
        ObjectReference::construct(
            universe(&rock_root, &owner),
            widget_type,
            object,
            &owner.bounds,
            &owner.workspace
        )
        .unwrap()
    );
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-026", "FR-008-AC-5")]
fn admitted_static_check_plans_nested_ieee_equality() {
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
    let nested_ieee = ValueType::collection(
        CollectionType::new(
            CollectionKind::Sequence,
            ValueType::Float(FloatType::exact(IeeeWidth::Binary64)),
            None,
        ),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("bounded nested IEEE descriptor");
    let checked = types
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::typed(
                nested_ieee
                    .checked_copy(&owner.bounds, &owner.workspace)
                    .expect("copy bounded IEEE descriptor"),
            ),
            EqualityOperand::typed(nested_ieee),
            &EnumMemberIndex::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("nested IEEE equality is admitted by the current semantic-value contract");
    assert_eq!(checked.schedule(), EqualitySchedule::Plan);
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
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::CheckedInvariant {
                cause: CheckedInvariantCause::EqualityOperandSourceNotAdmitted
            }
        )))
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
    let owner = request_owner();
    assert_eq!(
        left.occ(&owner.bounds, &owner.workspace)
            .expect("bounded occurrence count"),
        Integer::from(16_u64)
    );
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
    let types = TypeEnvironment::bounded(
        [
            CompositeDeclaration::new(first.clone(), "First", record_shape()),
            CompositeDeclaration::new(second.clone(), "Second", record_shape()),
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
    assert!(matches!(
        refusal,
        filament_semantic_value::declaration::EqualityCheckError::IllTyped(error)
            if error.cause == IllTypedCause::TypeMismatch
    ));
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
    let construction_owner = request_owner();
    let open = VariantId::construct(
        owner.clone(),
        cases[0].to_string(),
        &construction_owner.bounds,
        &construction_owner.workspace,
    )
    .expect("admitted OPEN case is nonempty");
    let shut = VariantId::construct(
        owner,
        cases[1].to_string(),
        &construction_owner.bounds,
        &construction_owner.workspace,
    )
    .expect("admitted SHUT case is nonempty");
    assert_ne!(open, shut);
    let first = Value::Enum(
        EnumMember::construct(
            open.clone(),
            0,
            &construction_owner.bounds,
            &construction_owner.workspace,
        )
        .unwrap(),
    );
    let same_variant = Value::Enum(
        EnumMember::construct(
            open,
            1,
            &construction_owner.bounds,
            &construction_owner.workspace,
        )
        .unwrap(),
    );
    let different_variant = Value::Enum(
        EnumMember::construct(
            shut,
            1,
            &construction_owner.bounds,
            &construction_owner.workspace,
        )
        .unwrap(),
    );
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
    let construction_owner = request_owner();
    let widget_universe = universe(&widget_root, &construction_owner);
    let rock_universe = universe(&rock_root, &construction_owner);
    let retained = reference(
        universe(&widget_root, &construction_owner),
        effective(&widget_type, &construction_owner),
        &construction_owner,
    );
    let same = reference(
        universe(&widget_root, &construction_owner),
        effective(&widget_type, &construction_owner),
        &construction_owner,
    );
    let distinct_owner = reference(
        universe(&widget_root, &construction_owner),
        gadget_type,
        &construction_owner,
    );
    // The operation supplies Rock's admitted universe for Widget's admitted
    // type. The malformed triple is made after both identities are admitted.
    let foreign = reference(
        universe(&rock_root, &construction_owner),
        effective(&widget_type, &construction_owner),
        &construction_owner,
    );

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
        filament_exact::planned_equality(&retained, &foreign, &owner.bounds, &owner.workspace),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(Refusal::ForeignReference { required, supplied })))
            if required == widget_universe && supplied == rock_universe
    ));
    let collection_type = CollectionType::new(
        CollectionKind::Set,
        ValueType::Reference(effective(&widget_type, &owner)),
        None,
    );
    let owner = request_owner();
    assert!(matches!(
        filament_exact::form_collection(
            &collection_type,
            vec![retained, foreign],
            &owner.bounds,
            &owner.workspace,
        ),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::ForeignReference { required, supplied }
        ))) if (required == widget_universe && supplied == rock_universe)
            || (required == rock_universe && supplied == widget_universe)
    ));
}

#[test]
#[trace("IT-016-SC-03", "TC-096", "TC-025", "TC-026", "FR-008-AC-5")]
fn admitted_membership_foreign_reference_names_retained_member_first() {
    let (widget_root, widget_type) = admitted_model_type("Widget");
    let (rock_root, _) = admitted_model_type("Rock");
    let owner = request_owner();
    let retained_universe = universe(&widget_root, &owner);
    let candidate_universe = universe(&rock_root, &owner);
    let retained = reference(
        universe(&widget_root, &owner),
        effective(&widget_type, &owner),
        &owner,
    );
    let candidate = reference(
        universe(&rock_root, &owner),
        effective(&widget_type, &owner),
        &owner,
    );
    assert_eq!(
        filament_exact::member_equal(&candidate, &retained, &owner.bounds, &owner.workspace),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::ForeignReference {
                required: retained_universe,
                supplied: candidate_universe,
            }
        )))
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
