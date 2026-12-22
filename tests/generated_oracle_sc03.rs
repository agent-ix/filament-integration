// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-019 SC-03: source occurrence and request identity are admitted separately.

#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/mod.rs"]
mod request_support;

#[path = "support/family_function_selection.rs"]
mod family_function_selection;

use self::family_function_selection::{body, declared};

use filament_contract_codegen::oracle::operator_catalog::IntegerOperator;
use filament_contract_codegen::{
    ClaimDisposition, ContractDriverResultSelection, ContractRequestPosition, ExactFunctionBody,
    ExactFunctionDeclaration, ExactFunctionItem, ExactFunctionRefusal, FunctionParameter,
    OracleGenerationError, PackageRequestError, generate_exact_function_oracles,
    routed_contract_lowering_profile,
};
use filament_contract_ir::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm, ContractDependencies, ContractPackageReadResult,
    ContractPackageWireV1,
};
use fsl_replay::{
    CompileUnit, DependencyInput, ReplayLimits, SourceIdentity, StageLimits,
    acquire_checked_closure,
};
use ix_trace_rs::trace;

const SOURCE: &str = concat!(
    "language \"ix:native\" edition \"1-draft\";\n",
    "profile v = \"filament.value.complete/v1\";\n",
    "function combine using v(left: Int[0,9], right: Int[0,9]): Integer pure { left + right }\n",
    "function exercise_a using v(left: Int[0,9], right: Int[0,9]): Integer pure { combine(left,right) }\n",
    "function exercise_b using v(x: Int[0,9], y: Int[0,9]): Integer pure { combine(x,y) }\n",
);

fn call_arguments(package: &CheckedPackageV2, call: &CheckedNodeId) -> Vec<CheckedNodeId> {
    let Some(CheckedTerm::Application { arguments, .. }) = package.term(call) else {
        panic!("the real source call has an application term");
    };
    assert!(
        matches!(&arguments[0], CheckedTerm::Reference { target } if target == &declared(package, "combine"))
    );
    arguments[1..]
        .iter()
        .map(|argument| match argument {
            CheckedTerm::Reference { target } => target.clone(),
            other => panic!("actual call argument must reference a checked node: {other:?}"),
        })
        .collect()
}

fn emitted_source(artifacts: &[filament_contract_codegen::Artifact]) -> &str {
    &artifacts
        .iter()
        .find(|artifact| artifact.path == "src/lib.rs")
        .expect("actual generated library")
        .contents
}

#[trace("TC-099", "IT-019-SC-03")]
#[test]
fn wrong_occurrence_refuses_without_changing_the_healthy_native_call() {
    let owner = request_support::request_owner::RequestOwner::new();
    let exec = owner.fsl_exec();
    let acquisition = acquire_checked_closure(
        CompileUnit {
            source: SourceIdentity::new("agent-ix", "oracle-function"),
            package_name: "oracle-function".to_owned(),
            path: "oracle-function.native",
            bytes: SOURCE.as_bytes(),
        },
        &fsl_model_intake::ModelPackageInput::new(),
        &DependencyInput::default(),
        StageLimits::default(),
        ReplayLimits::default(),
        &exec,
    )
    .expect("independent public source acquisition");
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    let CheckedPackageV2ReadResult::Admitted(package) = CheckedPackageV2::read(
        acquisition.package().package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) else {
        panic!("the exact public producer bytes admit");
    };
    let integer = package
        .resolved_graph()
        .nodes
        .iter()
        .filter(|node| {
            node.node_tag.as_ref() == "scalar_type" && node.semantic_form.as_ref() == "integer"
        })
        .collect::<Vec<_>>();
    assert_eq!(integer.len(), 1);
    let integer = integer[0].node_id.clone();
    let function_body = body(&package, "combine");
    let call_a = body(&package, "exercise_a");
    let call_b = body(&package, "exercise_b");
    assert_ne!(call_a, call_b, "distinct real source occurrences");
    let args_a = call_arguments(&package, &call_a);
    let args_b = call_arguments(&package, &call_b);
    assert_ne!(
        args_a, args_b,
        "the occurrences have different checked operands"
    );

    let requested = [function_body.clone(), call_a.clone(), call_b.clone()];
    let lowered = package
        .lower(
            &requested,
            &routed_contract_lowering_profile(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("bounded lowering completes");
    let contract = match ContractPackageWireV1::read_with_source(
        lowered
            .package
            .canonical_bytes()
            .expect("canonical lowering"),
        CheckedPackageReadLimits::bounded(),
        &ContractDependencies::new(),
        &package,
    )
    .expect("source-authenticated lowering")
    {
        ContractPackageReadResult::Admitted(package) => package,
        other => panic!("the actual lowered contract admits: {other:?}"),
    };
    let positions = requested
        .iter()
        .cloned()
        .map(|node_id| ContractRequestPosition::DriverItem {
            node_id,
            result_selection: ContractDriverResultSelection::NotApplicable,
        })
        .collect::<Vec<_>>();
    let accounted_call_a = contract.wire().feature_accounting[1].node_id().clone();
    let declaration = ExactFunctionDeclaration {
        node_id: function_body,
        name: "combine".to_owned(),
        parameters: ["left", "right"]
            .into_iter()
            .map(|name| FunctionParameter {
                name: name.to_owned(),
                type_node_id: integer.clone(),
            })
            .collect(),
        result_type: integer,
        body: ExactFunctionBody::Scalar {
            operator: IntegerOperator::Add,
        },
        capability_requirements: Vec::new(),
    };
    let healthy = ExactFunctionItem {
        call_node_id: call_b.clone(),
        function: "combine".to_owned(),
        argument_node_ids: args_b.clone(),
    };
    let wrong_occurrence = ExactFunctionItem {
        call_node_id: call_a.clone(),
        function: "combine".to_owned(),
        argument_node_ids: args_b,
    };
    let mixed = generate_exact_function_oracles(
        &package,
        &contract,
        &positions,
        &[0],
        std::slice::from_ref(&declaration),
        &[1, 2],
        &[wrong_occurrence, healthy.clone()],
        &owner.bounds,
        &owner.workspace,
    )
    .expect("one malformed item cannot fail healthy generation");
    assert_eq!(mixed.claim_map.items.len(), 2);
    let refused = mixed
        .claim_map
        .items
        .iter()
        .find(|claim| claim.node_id == call_a)
        .expect("wrong occurrence retains its original node identity");
    assert!(matches!(
        refused.result,
        ClaimDisposition::Refused {
            refusal: ExactFunctionRefusal::BodyMismatch
        }
    ));
    let mixed_healthy = mixed
        .claim_map
        .items
        .iter()
        .find(|claim| claim.node_id == call_b)
        .expect("healthy sibling keeps its own claim");
    let ClaimDisposition::Generated(mixed_generated) = &mixed_healthy.result else {
        panic!("healthy sibling generates: {:?}", mixed_healthy.result);
    };
    let standalone = generate_exact_function_oracles(
        &package,
        &contract,
        &positions,
        &[0],
        std::slice::from_ref(&declaration),
        &[2],
        &[healthy],
        &owner.bounds,
        &owner.workspace,
    )
    .expect("healthy item generates alone");
    let [standalone_claim] = standalone.claim_map.items.as_slice() else {
        panic!("one standalone healthy claim");
    };
    assert_eq!(
        mixed_healthy, standalone_claim,
        "same disposition and symbol"
    );
    assert_eq!(mixed.location_map, standalone.location_map);
    assert_eq!(
        emitted_source(&mixed.artifacts),
        emitted_source(&standalone.artifacts),
        "refused occurrence emits no function and cannot alter the healthy one"
    );

    let mut wrong_positions = positions.clone();
    wrong_positions[1] = ContractRequestPosition::DriverItem {
        node_id: call_b.clone(),
        result_selection: ContractDriverResultSelection::NotApplicable,
    };
    let wrong_request = generate_exact_function_oracles(
        &package,
        &contract,
        &wrong_positions,
        &[0],
        std::slice::from_ref(&declaration),
        &[1],
        &[ExactFunctionItem {
            call_node_id: call_b.clone(),
            function: "combine".to_owned(),
            argument_node_ids: args_a.clone(),
        }],
        &owner.bounds,
        &owner.workspace,
    );
    assert!(
        matches!(
            &wrong_request,
            Err(OracleGenerationError::PackageRequest(PackageRequestError::AccountingIdentity {
                accounting_index: 1,
                requested,
                accounted,
            })) if requested == &call_b && accounted == &accounted_call_a
        ),
        "wrong accounting identity: {wrong_request:?}"
    );

    let wrong_item = generate_exact_function_oracles(
        &package,
        &contract,
        &positions,
        &[0],
        &[declaration],
        &[1],
        &[ExactFunctionItem {
            call_node_id: call_b.clone(),
            function: "combine".to_owned(),
            argument_node_ids: args_a,
        }],
        &owner.bounds,
        &owner.workspace,
    );
    assert!(
        matches!(
            &wrong_item,
            Err(OracleGenerationError::PackageRequest(PackageRequestError::Identity {
                request_index: 1,
                requested,
                accounted,
        })) if requested == &call_b && accounted == &call_a
        ),
        "wrong item identity: {wrong_item:?}"
    );

    let driver = include_str!("support/function_observation.rs")
        .replace("__AUTHORED_SOURCE__", &format!("{SOURCE:?}"))
        .replace("__GENERATED_SYMBOL__", &mixed_generated.oracle_symbol);
    let driver = driver.replace(
        "include!(\"family_function_selection.rs\");",
        include_str!("support/family_function_selection.rs"),
    );
    let driver = driver.replace(
        "include!(\"request_owner.rs\");",
        include_str!("support/request_owner.rs"),
    );
    let observations = generated_oracle::execute(&mixed.artifacts, &driver);
    assert_eq!(
        observations,
        ["whole-function-envelope: direct checked call, typed size stop, source input refusals"]
    );
}
