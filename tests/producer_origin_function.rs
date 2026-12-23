// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-016-SC-04 / TC-096: producer-owned checked function calls.

#[path = "support/producer_origin.rs"]
mod producer_origin_support;
mod support;

use std::sync::OnceLock;

use filament_contract_ir::{CheckedNodeOwner, CheckedPackageV2};
use filament_eval::{CallFailure, FamilyOutcome};
use filament_exact::{CancelCause, Integer, LimitKind, Outcome, Stop, Value, ValueLimits};
use filament_semantic_value::checking::CheckingLimits;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::{QualifiedName, SourceIdentity};
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::PackageDeclarations,
    model::{intake::SelectedModels, object_environment::ObjectEnvironment},
};
use ix_trace_rs::trace;

const SOURCE_PATH: &str = "program.native";
const SOURCE: &str = "language \"ix:native\" edition \"1-draft\";\n\
profile v = \"filament.value.complete/v1\";\n\
function identity_fn using v(x: Boolean): Boolean pure { x }\n\
function leaf using v(x: Integer): Integer pure { x + 1 }\n\
function parent using v(x: Integer): Integer pure { leaf(x) }\n";

fn admitted() -> &'static CheckedPackageV2 {
    static PACKAGE: OnceLock<CheckedPackageV2> = OnceLock::new();
    PACKAGE.get_or_init(|| {
        producer_origin_support::emit_and_read_checked_v2(
            producer_origin_support::CheckedProducerRequest {
                source_path: SOURCE_PATH,
                source: SOURCE,
                package_name: "agent-ix/it-016-functions",
                models: &[],
                execution_points: None,
            },
        )
    })
}

fn checked() -> CheckedPackage {
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        SourceIdentity::new("agent-ix", "it-016-functions"),
        SOURCE_PATH,
        SOURCE.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("producer source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("producer function forms build");
    let owner = support::request_owner::RequestOwner::new();
    let graph = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "agent-ix/it-016-functions".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("producer declarations assemble")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect("producer declarations check");
    CheckedPackage::link(graph)
}

fn call(
    package: &CheckedPackage,
    name: &str,
    arguments: Vec<Value>,
    owner: &support::request_owner::RequestOwner,
) -> Result<filament_eval::Evaluation, CallFailure> {
    let naming = support::request_owner::RequestOwner::new();
    let mut context = owner.eval_context();
    package.call(
        &QualifiedName::unqualified(name, &naming.bounds, &naming.workspace)
            .expect("function name is unqualified"),
        arguments,
        &ObjectEnvironment::default(),
        &mut context,
    )
}

#[test]
#[trace(
    "IT-016-SC-05",
    "TC-096",
    "IT-016-SC-04",
    "TC-194",
    "FR-273-AC-2",
    "FR-273-AC-3"
)]
fn producer_function_calls_preserve_identity_nested_result_and_typed_refusals() {
    let source_package = admitted();
    for name in ["identity_fn", "leaf", "parent"] {
        let nodes = source_package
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
            panic!("one producer declaration for {name}");
        };
        assert!(matches!(
            &node.owner,
            Some(CheckedNodeOwner::Source { identity, .. })
                if identity.as_ref() == "source:program.native"
        ));
    }

    let package = checked();
    let result = call(
        &package,
        "parent",
        vec![Value::Integer(Integer::from(3_u64))],
        &support::request_owner::RequestOwner::new(),
    )
    .expect("producer parent call is admitted");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value)))
            if value == Integer::from(4_u64)
    ));

    let bounded = support::request_owner::RequestOwner::with_limits(ValueLimits {
        integer_bits: 2,
        ..support::request_owner::test_value_limits()
    });
    let stopped = call(
        &package,
        "parent",
        vec![Value::Integer(Integer::from(3_u64))],
        &bounded,
    )
    .expect("the nested call reaches a typed scalar stop");
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 2,
            ..
        }))
    ));
    assert!(matches!(
        stopped.location.as_ref().map(|location| &location.origin),
        Some(filament_semantic_value::location::ExpressionOwner::Body { function, .. })
            if function == "leaf"
    ));

    for (name, arguments, expected) in [
        (
            "identity_fn",
            vec![],
            filament_semantic_value::call::InputRefusal::Arity {
                declared: 1,
                supplied: 0,
            },
        ),
        (
            "identity_fn",
            vec![Value::Integer(Integer::one())],
            filament_semantic_value::call::InputRefusal::WrongValueKind { parameter: 0 },
        ),
        (
            "missing",
            vec![],
            filament_semantic_value::call::InputRefusal::UnknownFunction("missing".to_owned()),
        ),
    ] {
        assert!(matches!(
            call(
                &package,
                name,
                arguments,
                &support::request_owner::RequestOwner::new(),
            ),
            Err(CallFailure::Input(actual)) if actual == expected
        ));
    }

    let cancelled = support::request_owner::RequestOwner::cancelled(CancelCause::Deadline);
    let stopped = call(
        &package,
        "parent",
        vec![Value::Integer(Integer::from(3_u64))],
        &cancelled,
    )
    .expect("cancellation is returned as a public outcome");
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Deadline,
        }))
    ));
    let retry = call(
        &package,
        "parent",
        vec![Value::Integer(Integer::from(3_u64))],
        &support::request_owner::RequestOwner::new(),
    )
    .expect("a fresh request can retry after cancellation");
    assert!(matches!(
        retry.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value)))
            if value == Integer::from(4_u64)
    ));
}
