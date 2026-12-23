// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original protocol-stage equality evaluated by the checked FSL route.

#[path = "support/cargo_command.rs"]
mod cargo_command;
#[path = "support/mod.rs"]
mod request_support;
#[path = "support/fsl_root.rs"]
mod support;
use filament_contract_codegen::{
    ClaimDisposition, CompositeEqualityItem, CompositeOperationProvenance,
    ContractDriverResultSelection, ContractRequestPosition, EqualityOperandDescriptor,
    EqualityOperatorKind, UpstreamBlocker,
};
use filament_contract_ir::{
    CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2, CheckedPackageV2ReadResult,
    CheckedTerm, ContractDependencies, ContractPackageReadResult, ContractPackageWireV1,
};
use filament_eval::FamilyOutcome;
use filament_exact::{Outcome, Value};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_package::{EmitRequest, emit};
use ix_trace_rs::trace;

#[trace("TC-105", "IT-019-SC-05")]
#[test]
fn original_protocol_finish_equality_retains_its_source_occurrence() {
    for (syntax, expected) in [("=", true), ("!=", false)] {
        let source = concat!(
            "language \"ix:native\" edition \"1-draft\";\n",
            "profile v = \"filament.value.complete/v1\";\n",
            "profile p = \"filament.protocol.finite-global/v1\";\n",
            "model M = \"acme/orders\";\n",
            "tuple Pair(Boolean, Boolean);\n",
            "function makePair using v(): Pair pure { Pair(true,false) }\n",
            "protocol Inspect using p over (input: M::Gadget) on origin {\n",
            "role Viewer on M::Gadget;\n",
            "run sequence Main {}\n",
            "finish End as (outcome: Pair) { outcome = outcome };\n",
            "}\n",
        )
        .replace("outcome = outcome", &format!("outcome {syntax} outcome"));
        let model =
            std::fs::read(support::fsl_root().join("tests/fixtures/spine-model.semantic-ir.json"))
                .expect("lock-selected model input");
        let checked = checked(&source, &model);
        assert_generated_claim_provenance(&source, &model, &checked, syntax);
        let protocol = checked
            .checker_record()
            .checked()
            .protocol("Inspect")
            .expect("checked protocol");
        let [slot] = protocol.slots().bodies() else {
            panic!("one finish body");
        };
        let (finish_node, _) = protocol.finish().expect("finish identity");
        assert_eq!(slot.node(), finish_node);
        let source_location = slot.body().root().location();
        let outcome_slot = protocol
            .slots()
            .scopes()
            .binders()
            .iter()
            .position(|binder| binder.name() == "outcome")
            .expect("outcome slot");
        let constructor_owner = request_support::request_owner::RequestOwner::new();
        let constructor_name = QualifiedName::unqualified(
            "makePair".to_owned(),
            &constructor_owner.bounds,
            &constructor_owner.workspace,
        )
        .expect("constructor name");
        let constructor = checked
            .call(
                &constructor_name,
                Vec::new(),
                &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                &mut constructor_owner.eval_context(),
            )
            .expect("source tuple constructor");
        let FamilyOutcome::Evaluated(Outcome::Completed(input @ Value::Composite(_))) =
            constructor.outcome
        else {
            panic!("tuple constructor completes: {:?}", constructor.outcome);
        };
        assert!(constructor.location.is_none());
        assert!(constructor.losses.is_empty());
        let mut frame = std::iter::repeat_with(|| None)
            .take(protocol.slots().scopes().binders().len())
            .collect::<Vec<_>>();
        frame[outcome_slot] = Some(input);
        let owner = request_support::request_owner::RequestOwner::new();
        let evaluation = fsl_eval::value::evaluate_protocol_slot(
            &checked,
            slot.body(),
            frame,
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut owner.eval_context(),
        )
        .expect("original finish body evaluation");
        assert!(
            matches!(evaluation.outcome,FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual))) if actual==expected),
            "{syntax}: {:?}",
            evaluation.outcome
        );
        assert!(evaluation.location.is_none());
        assert!(evaluation.losses.is_empty());
        assert_eq!(source_location.origin, slot.body().root().location().origin);
    }
}

fn assert_generated_claim_provenance(
    source: &str,
    model: &[u8],
    checked: &fsl_package::CheckedPackage,
    syntax: &str,
) {
    let emission = emit(
        checked,
        &EmitRequest::new(fsl_package::EmitLimits::new(
            fsl_replay::spine::EMIT_OUTPUT_BYTES_DEFAULT,
        )),
    )
    .expect("protocol equality source emits");
    assert!(emission.omitted().is_empty());
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    evidence.support_feature("filament.protocol.finite-global/v1");
    evidence
        .insert_domain_package_document("acme/orders", model)
        .expect("original model evidence");
    let CheckedPackageV2ReadResult::Admitted(package) = CheckedPackageV2::read(
        emission.package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) else {
        panic!("producer-emitted protocol equality package admits");
    };
    let nodes = package
        .resolved_graph()
        .nodes
        .iter()
        .filter(|node| node.semantic_form.as_ref() == "binary")
        .collect::<Vec<_>>();
    let [node] = nodes.as_slice() else {
        panic!("one source-authenticated protocol equality node");
    };
    let correspondences = package
        .checked_term_data()
        .expect("checked protocol term data")
        .protocol_locations
        .iter()
        .filter(|row| row.application == node.node_id)
        .collect::<Vec<_>>();
    let [correspondence] = correspondences.as_slice() else {
        panic!("one original protocol equality occurrence");
    };
    let owner = request_support::request_owner::RequestOwner::new();
    assert_eq!(
        package
            .protocol_location_bounded(
                &correspondence.application,
                &correspondence.occurrence,
                correspondence.term_ordinal,
                &owner.bounds,
                &owner.workspace,
            )
            .expect("the original protocol occurrence is retained"),
        *correspondence
    );
    assert!(correspondence.location.path.is_empty());
    let CheckedTerm::Application { arguments, .. } = &node.body else {
        panic!("protocol equality application");
    };
    let operand = |index| {
        let CheckedTerm::Reference { target } = &arguments[index] else {
            panic!("protocol equality binder reference");
        };
        let source = package
            .resolved_graph()
            .nodes
            .iter()
            .find(|candidate| &candidate.node_id == target)
            .expect("checked protocol binder");
        EqualityOperandDescriptor::typed(source.semantic_type.clone())
    };
    let item = CompositeEqualityItem {
        node_id: node.node_id.clone(),
        operator: if syntax == "=" {
            EqualityOperatorKind::Equal
        } else {
            EqualityOperatorKind::NotEqual
        },
        left: operand(0),
        right: operand(1),
    };
    let owner = request_support::request_owner::RequestOwner::new();
    let model_input = fsl_model_intake::package_input([model], &owner.bounds, &owner.workspace)
        .expect("model intake");
    let exec = owner.fsl_exec();
    let acquisition = fsl_replay::compile_admitted(
        fsl_replay::CompileRequest::new(
            fsl_replay::CompileUnit {
                source: fsl_replay::SourceIdentity::new("agent-ix", "protocol-equality"),
                package_name: "agent-ix/protocol-equality".to_owned(),
                path: "protocol-equality.native",
                bytes: source.as_bytes(),
            },
            &model_input,
            &fsl_replay::DependencyInput::default(),
            Default::default(),
            Default::default(),
        ),
        &exec,
    )
    .expect("independent source acquisition");
    assert_eq!(acquisition.package().bytes(), emission.package().bytes());
    let lowered = package
        .lower(
            std::slice::from_ref(&item.node_id),
            &filament_contract_codegen::routed_contract_lowering_profile(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("bounded protocol lowering");
    let ContractPackageReadResult::Admitted(contract) = ContractPackageWireV1::read_with_source(
        lowered
            .package
            .canonical_bytes()
            .expect("lowered protocol equality"),
        CheckedPackageReadLimits::bounded(),
        &ContractDependencies::new(),
        &package,
    )
    .expect("contract source authentication") else {
        panic!("protocol equality contract admits");
    };
    let output = filament_contract_codegen::generate_composite_equality_oracles(
        &contract,
        Some(&package),
        Some(acquisition.context()),
        &[ContractRequestPosition::DriverItem {
            node_id: item.node_id.clone(),
            result_selection: ContractDriverResultSelection::NotApplicable,
        }],
        &[0],
        &[item],
        Default::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("protocol equality generation");
    let [claim] = output.claim_map.items.as_slice() else {
        panic!("one protocol equality claim");
    };
    assert_eq!(
        claim.operation.provenance,
        CompositeOperationProvenance::CallerDeclared {
            blocked_on: UpstreamBlocker::OperationIdentityNotConsumed,
        }
    );
    assert!(matches!(&claim.result, ClaimDisposition::Generated(_)));
}

fn checked(source: &str, model: &[u8]) -> fsl_package::CheckedPackage {
    let owner = request_support::request_owner::RequestOwner::new();
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "protocol-equality"),
        "protocol-equality.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("source forms");
    let model_input = fsl_model_intake::package_input([model], &owner.bounds, &owner.workspace)
        .expect("model input");
    let models = fsl_semantics::model::intake::admit_unit(
        &unit.selections().models,
        &model_input,
        Default::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("model selection");
    fsl_package::CheckedPackage::link(
        fsl_semantics::check::PackageDeclarations::assemble(
            parsed.source().reference().clone(),
            "agent-ix/protocol-equality".to_owned(),
            unit,
            models,
            Vec::new(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("package assembly")
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            Default::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("package check"),
    )
}
