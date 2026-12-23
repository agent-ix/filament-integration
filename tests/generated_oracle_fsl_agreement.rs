// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked-source evidence that unbounded scalar operations retain their typed
//! codegen refusal under the Bounds migration.

#[path = "support/mod.rs"]
mod support;

use filament_contract_codegen::{derive_exact_scalar_items, ExactScalarRefusal};
use filament_contract_ir::{
    read_checked_package, CheckedNodeId, CheckedPackageDispatchResult, CheckedPackageEvidence,
    CheckedPackageReadLimits, CheckedPackageV2, CheckedTerm,
};
use filament_eval::FamilyOutcome;
use filament_exact::{Integer, Outcome, Value};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_semantics::model::accounting::ModelNormalizationLimits;
use ix_trace_rs::trace;

struct Admitted {
    qsl: fsl_replay::spine::CheckedUnit,
    ir: CheckedPackageV2,
}

fn admit(source: &str) -> Admitted {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n{source}"
    );
    let owner = crate::support::request_owner::RequestOwner::new();
    let cancel = &owner.cancel;
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_replay::SourceIdentity::new("agent-ix", "oracle-agreement"),
            path: "oracle-agreement.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &cancel,
    )
    .expect("the source parses");
    let models = fsl_replay::spine::select(
        parsed.value(),
        &fsl_model_intake::package_input(
            std::iter::empty::<&[u8]>(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("no selected domain packages"),
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original empty model selection");
    let checked = fsl_replay::spine::check(
        parsed.value(),
        fsl_replay::spine::UnitCheckOptions::new(
            "agent-ix/oracle-agreement".to_owned(),
            models.value(),
            &fsl_replay::spine::DependencyInput::default(),
            fsl_replay::spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .expect("the source checks");
    let emission = fsl_replay::spine::package(
        checked.value(),
        fsl_replay::spine::PackageEmissionLimits::default(),
        &cancel,
    )
    .expect("the real checked source emits");
    let bytes = emission.value().package().bytes();
    let wire: serde_json::Value = serde_json::from_slice(bytes).expect("emission JSON");
    let mut evidence = CheckedPackageEvidence::new();
    for feature in wire["lock"]["required_features"]
        .as_array()
        .expect("feature array")
    {
        evidence.support_feature(feature.as_str().expect("feature name"));
    }
    let ir = match read_checked_package(bytes, CheckedPackageReadLimits::bounded(), &evidence) {
        CheckedPackageDispatchResult::AdmittedV2(package) => *package,
        other => panic!("the emitted bytes must admit: {other:?}"),
    };
    Admitted {
        qsl: checked.into_value(),
        ir,
    }
}

fn evaluate(admitted: &Admitted, function: &str, arguments: Vec<Value>) -> Value {
    let owner = crate::support::request_owner::RequestOwner::new();
    let evaluation = admitted
        .qsl
        .package()
        .call(
            &QualifiedName::unqualified(function.to_owned(), &owner.bounds, &owner.workspace)
                .expect("checked function name"),
            arguments,
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut owner.eval_context(),
        )
        .expect("the checked source evaluates");
    let FamilyOutcome::Evaluated(Outcome::Completed(value)) = evaluation.outcome else {
        panic!("checked source completes: {:?}", evaluation.outcome);
    };
    assert!(evaluation.location.is_none());
    value
}

fn assert_value(actual: Value, expected: Value, context: &str) {
    match (actual, expected) {
        (Value::Boolean(actual), Value::Boolean(expected)) => assert_eq!(actual, expected),
        (Value::Integer(actual), Value::Integer(expected)) => assert_eq!(actual, expected),
        (actual, expected) => panic!("{context}: value mismatch: {actual:?} != {expected:?}"),
    }
}

/// The real checked Boolean body preserves both rows of the negation truth table.
#[trace("TC-099")]
#[test]
fn checked_boolean_negation_matches_its_truth_table() {
    let admitted = admit("function negation using v(x: Boolean): Boolean pure { not x }");
    assert_value(
        evaluate(&admitted, "negation", vec![Value::Boolean(false)]),
        Value::Boolean(true),
        "negation(false)",
    );
    assert_value(
        evaluate(&admitted, "negation", vec![Value::Boolean(true)]),
        Value::Boolean(false),
        "negation(true)",
    );
}

/// Preserve the five binary operator tables from the generated scalar cohort.
#[trace("TC-099")]
#[test]
fn checked_binary_boolean_operators_match_their_truth_tables() {
    for (name, operator, expected) in [
        ("and_case", "and", [false, false, false, true]),
        ("or_case", "or", [false, true, true, true]),
        ("implies_case", "implies", [true, true, false, true]),
        ("equal_case", "=", [true, false, false, true]),
        ("unequal_case", "!=", [false, true, true, false]),
    ] {
        let source = format!(
            "function {name} using v(a: Boolean, b: Boolean): Boolean pure {{ a {operator} b }}"
        );
        let admitted = admit(&source);
        for (index, (left, right)) in [(false, false), (false, true), (true, false), (true, true)]
            .into_iter()
            .enumerate()
        {
            assert_value(
                evaluate(
                    &admitted,
                    name,
                    vec![Value::Boolean(left), Value::Boolean(right)],
                ),
                Value::Boolean(expected[index]),
                &format!("{operator}({left}, {right})"),
            );
        }
    }
}

/// A real checked integer body returns its bounded result at the source route.
#[trace("TC-099")]
#[test]
fn checked_bounded_integer_source_returns_five() {
    let admitted = admit("function step using v(x: Int[0, 9]): Int[0,10] pure { x + 1 }");
    assert_value(
        evaluate(
            &admitted,
            "step",
            vec![Value::Integer(Integer::from(4_i64))],
        ),
        Value::Integer(Integer::from(5_i64)),
        "step(4)",
    );
}

fn operation_nodes(package: &CheckedPackageV2, identity: &str) -> Vec<CheckedNodeId> {
    package
        .resolved_graph()
        .nodes
        .iter()
        .filter_map(|node| match package.term(&node.node_id) {
            Some(CheckedTerm::Application { operation, .. })
                if operation.identity() == Some(identity) =>
            {
                Some(node.node_id.clone())
            }
            _ => None,
        })
        .collect()
}

/// A checked source without a finite result bound retains its typed refusal.
#[trace("TC-099")]
#[test]
fn unbounded_fsl_integer_source_retains_the_codegen_bound_refusal() {
    let admitted = admit("function unbounded using v(): Integer pure { 4 + 1 }");
    let nodes = operation_nodes(&admitted.ir, "filament.op.integer.add");
    assert_eq!(nodes.len(), 1, "one selected source operation");
    let owner = crate::support::request_owner::RequestOwner::new();
    let results = derive_exact_scalar_items(&admitted.ir, &nodes, &owner.bounds, &owner.workspace)
        .expect("bounded exact-scalar derivation completes");
    let [Err(ExactScalarRefusal::RequiresBound { unbounded_type })] = results.as_slice() else {
        panic!("the unbounded source retains RequiresBound: {results:?}")
    };
    let declared = admitted
        .ir
        .resolved_graph()
        .nodes
        .iter()
        .find(|node| node.node_id == *unbounded_type)
        .expect("the refused type is admitted");
    assert_eq!(declared.node_tag.as_ref(), "scalar_type");
    assert_eq!(declared.semantic_form.as_ref(), "integer");
}
