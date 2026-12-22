// SPDX-License-Identifier: AGPL-3.0-or-later
//! U33 original literal and admitted model operation parameter types.

#[path = "support/tc187_p8_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;

use filament_contract_ir::{CheckedNodeOwner, CheckedTerm, LiteralKind};
use filament_exact::ValueType;
use fsl_model_intake::package_input;
use fsl_semantics::model::{accounting::ModelNormalizationLimits, intake::admit_unit};
use ix_trace_rs::trace;
use serde_json::{Value, json};

fn u33() {
    source::vector(
        "U33",
        "Lower `f(3 ms)` and a domain-package operation parameter `typeRef` naming `ms` (FR-142-AC-14)",
        "a `literal` of `value_kind` `quantity` typed by the node of `ms`, and a member type that is that node; the exact wire vectors are TC-233 QL-01 to QL-04 and TC-280 MU-01 to MU-06",
    );
}

#[trace("TC-107", "FSpec-TC-187", "FSpec-FR-142-AC-14")]
#[test]
fn original_call_literal_is_typed_by_the_declared_ms_node() {
    u33();
    let text = format!(
        "{}{}function f using v(d: Quantity<ms>): Boolean pure {{ true }}\n\
         function invoke using v(): Boolean pure {{ f(3 ms) }}",
        source::HEADER,
        source::UNITS,
    );
    let parsed = source::parsed("quantity-call", &text);
    let checked = source::checked(
        &parsed,
        "agent-ix/tc187-p8-literal",
        &fsl_model_intake::ModelPackageInput::new(),
    )
    .expect("f(3 ms) checks");
    let admitted = source::emitted(&checked, None);
    let nodes = &admitted.resolved_graph().nodes;
    let ms = nodes
        .iter()
        .find(|node| {
            node.semantic_form.as_ref() == "unit"
                && node.declaration.as_ref().is_some_and(|decl| {
                    decl.qualified_name
                        .last()
                        .is_some_and(|name| name.as_ref() == "ms")
                })
        })
        .expect("original declared ms node");
    let literals: Vec<_> = nodes
        .iter()
        .filter_map(|node| match &node.body {
            CheckedTerm::Literal {
                type_id,
                value_kind,
                value,
            } if *value_kind == LiteralKind::Quantity => Some((node, type_id, value)),
            _ => None,
        })
        .collect();
    let [(literal, type_id, value)] = literals.as_slice() else {
        panic!("one original quantity literal: {nodes:#?}");
    };
    assert_eq!(value.as_str(), Some("3"));
    assert_eq!(literal.semantic_type, ms.node_id);
    assert_eq!(**type_id, ms.node_id);
    let start = text.find("3 ms").expect("original call literal");
    assert!(
        admitted
            .source_map()
            .iter()
            .any(|entry| entry.node_id == literal.node_id
                && entry.regions.iter().any(|region| (region.start, region.end)
                    == (start as u64, (start + "3 ms".len()) as u64))),
        "literal correspondence retains the original call argument"
    );
}

const MODEL: &str = "agent-ix/namespace-clock";
const TIMER: &str = "ix://agent-ix/namespace-clock/Timer";

fn origin() -> Value {
    json!({"source": {"sourceIdentity": "ix://agent-ix/namespace-clock/design", "path": "clock.fspec", "startLine": 1, "startColumn": 1}})
}

fn document() -> Vec<u8> {
    let operation = format!("{TIMER}/delay");
    let parameter = format!("{operation}/elapsed");
    serde_json::to_vec(&json!({
        "contractVersion": "2.0.0", "canonicalization": {"algorithm": "rfc8785-v1"},
        "source": {"identity": "ix://agent-ix/namespace-clock/design", "version": "1.0.0", "dialect": "spec-bundle"},
        "package": {"identity": MODEL, "version": "1.0.0", "mappingVersions": [], "profileVersions": []},
        "occurrences": [], "extensions": [], "populations": [],
        "constructs": [{"kind": {"module": MODEL, "name": "timer"}, "moduleVersion": "1.0.0", "construct": {"identity": "none", "shape": "record", "members": {}, "meaning": "filament.meaning.model.object-type/v1"}}],
        "types": [{"identity": TIMER, "displayName": "Timer", "kind": {"module": MODEL, "name": "timer"}, "roles": [], "origin": origin(), "constraints": [], "extensions": [], "unknownPolicy": "reject", "supertypes": [], "fields": [], "relationships": [],
            "operations": [{"identity": operation, "name": "delay", "params": [{"identity": parameter, "name": "elapsed", "typeRef": "ix://filament/unit/ms", "presence": "required", "nullable": false, "defaultKind": "none", "multiplicity": {"lower": 1, "upper": 1, "ordered": false, "unique": true}, "origin": origin()}], "pre": [], "post": [], "frame": {"modifies": [], "creates": [], "deletes": []}, "origin": origin()}]
        }]
    })).expect("original native domain document")
}

#[trace("TC-107", "FSpec-TC-187", "FSpec-FR-142-AC-14")]
#[test]
fn admitted_operation_parameter_names_the_original_ms_unit() {
    u33();
    let document = document();
    let text = format!(
        "{}profile m = \"filament.model.complete/v1\";\nmodel Clock = \"{MODEL}\";\n{}\
         function retain using v(d: Quantity<ms>): Quantity<ms> pure {{ d }}\n\
         pre Delay using m on Clock::Timer::delay {{ elapsed = elapsed }}",
        source::HEADER,
        source::UNITS,
    );
    let parsed = source::parsed("model-operation", &text);
    let request_owner = support::request_owner::RequestOwner::new();
    let input = package_input(
        [document.as_slice()],
        &request_owner.bounds,
        &request_owner.workspace,
    )
    .expect("native model identity");
    let models = admit_unit(
        &parsed.unit().selections().models,
        &input,
        ModelNormalizationLimits::default(),
        &request_owner.bounds,
        &request_owner.workspace,
    )
    .expect("native domain intake");
    let owner = models[0]
        .view
        .type_identities()
        .iter()
        .find(|(key, _)| key.node == TIMER)
        .expect("admitted Timer owner")
        .1
        .clone();
    let checked = source::checked(&parsed, "agent-ix/tc187-p8-member", &input)
        .expect("model operation checks");
    let graph = checked.package().checker_record();
    let retain = graph
        .checked()
        .functions()
        .callable("retain")
        .expect("quantity function");
    let [(_, expected @ ValueType::Quantity(_))] = retain.parameters() else {
        panic!("retain quantity parameter");
    };
    let operations: Vec<_> = graph
        .scope()
        .operations()
        .declared_by(owner)
        .iter()
        .filter(|operation| operation.name() == "delay")
        .collect();
    let [operation] = operations.as_slice() else {
        panic!("one original model operation: {operations:?}");
    };
    assert_eq!(
        operation.parameters(),
        &[(
            "elapsed".to_owned(),
            expected
                .checked_copy(&request_owner.bounds, &request_owner.workspace)
                .expect("parameter type copy admits"),
        )]
    );
    let admitted = source::emitted(&checked, Some((MODEL, &document)));
    let nodes = &admitted.resolved_graph().nodes;
    let ms = nodes
        .iter()
        .find(|node| {
            node.semantic_form.as_ref() == "unit"
                && node.declaration.as_ref().is_some_and(|decl| {
                    decl.qualified_name
                        .last()
                        .is_some_and(|name| name.as_ref() == "ms")
                })
        })
        .expect("source ms unit retained");
    let clauses: Vec<_> = nodes
        .iter()
        .filter(|node| node.semantic_form.as_ref() == "state_clause")
        .collect();
    let [clause] = clauses.as_slice() else {
        panic!("one original Delay clause: {clauses:?}");
    };
    let CheckedTerm::Application {
        operation,
        arguments,
        ..
    } = &clause.body
    else {
        panic!("state clause application");
    };
    assert_eq!(operation.identity(), Some("filament.op.state.clause"));
    let [
        CheckedTerm::Aggregate {
            members: parameters,
            ..
        },
        CheckedTerm::Reference { target: anchor },
        _,
    ] = arguments.as_slice()
    else {
        panic!("clause signature and original anchor: {arguments:?}");
    };
    let [_, CheckedTerm::Reference { target: parameter }] = parameters.as_slice() else {
        panic!("self and elapsed parameters: {parameters:?}");
    };
    let parameter = nodes
        .iter()
        .find(|node| &node.node_id == parameter)
        .expect("original operation elapsed binder");
    assert_eq!(parameter.semantic_form.as_ref(), "parameter");
    assert_eq!(parameter.semantic_type, ms.node_id);
    let anchor = nodes
        .iter()
        .find(|node| &node.node_id == anchor)
        .expect("original delay operation anchor");
    let CheckedTerm::OperationAnchorBody(body) = &anchor.body else {
        panic!("typed operation anchor");
    };
    let CheckedTerm::Binding { name, value, .. } = &body.members[0] else {
        panic!("context binding");
    };
    assert_eq!(name.as_ref(), "context");
    let CheckedTerm::Reference { target } = value.as_ref() else {
        panic!("original context reference");
    };
    let context = nodes
        .iter()
        .find(|node| &node.node_id == target)
        .expect("original Timer model node");
    assert!(
        matches!(&context.owner, Some(CheckedNodeOwner::Model { identity, node }) if identity.as_ref() == MODEL && node.as_ref() == TIMER)
    );
    let CheckedTerm::Binding { name, value, .. } = &body.members[1] else {
        panic!("operation binding");
    };
    assert_eq!(name.as_ref(), "operation");
    let CheckedTerm::Literal { value, .. } = value.as_ref() else {
        panic!("operation name literal");
    };
    assert_eq!(value.as_str(), Some("delay"));
}
