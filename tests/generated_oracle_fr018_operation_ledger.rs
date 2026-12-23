// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-018 composite equality cells evaluated through checked FSL source routes.

#[path = "support/family_function_selection.rs"]
mod family_function_selection;
#[path = "support/mod.rs"]
mod request_support;

use family_function_selection::body;

use filament_contract_codegen::{
    ClaimDisposition, CompositeEqualityItem, CompositeEqualityRefusal,
    CompositeOperationProvenance, ContractDriverResultSelection, ContractRequestPosition,
    EqualityOperandDescriptor, EqualityOperatorKind, UpstreamBlocker,
    generate_composite_equality_oracles, routed_contract_lowering_profile,
};
use filament_contract_ir::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm, ContractDependencies, ContractPackageReadResult,
    ContractPackageWireV1,
};
use filament_eval::FamilyOutcome;
use filament_exact::{Outcome, Value};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_replay::{
    CheckedClosureCompilation, CompileUnit, DependencyInput, ReplayLimits, SourceIdentity,
    StageLimits, acquire_checked_closure,
};
use ix_trace_rs::trace;

/// Original declarations, closed input constructors and one comparison per
/// operator for each selected shape.
const SOURCE: &str = concat!(
    "language \"ix:native\" edition \"1-draft\";\n",
    "profile v = \"filament.value.complete/v1\";\n",
    "tuple Pair(Boolean, Boolean);\n",
    "union Choice { First, Second }\n",
    "union PayloadChoice { Left(Int[0,9]), Right(Int[0,9]) }\n",
    "record Tree { kids: Sequence<Tree>[0,3]; }\n",
    "record Node { id: Int[0,9]; next: Node?; }\n",
    "record Flag { flag: Boolean; }\n",
    "record Outer { inner: Flag; level: Int[0,9]; }\n",
    "function pairEq using v(left: Pair, right: Pair): Boolean pure { left = right }\n",
    "function pairNe using v(left: Pair, right: Pair): Boolean pure { left != right }\n",
    "function flagEq using v(left: Flag, right: Flag): Boolean pure { left = right }\n",
    "function flagNe using v(left: Flag, right: Flag): Boolean pure { left != right }\n",
    "function outerEq using v(left: Outer, right: Outer): Boolean pure { left = right }\n",
    "function outerNe using v(left: Outer, right: Outer): Boolean pure { left != right }\n",
    "function seqEq using v(left: Sequence<Int[0,9]>[0,4], right: Sequence<Int[0,9]>[0,4]): Boolean pure { left = right }\n",
    "function seqNe using v(left: Sequence<Int[0,9]>[0,4], right: Sequence<Int[0,9]>[0,4]): Boolean pure { left != right }\n",
    "function choiceEq using v(left: Choice, right: Choice): Boolean pure { left = right }\n",
    "function choiceNe using v(left: Choice, right: Choice): Boolean pure { left != right }\n",
    "function payloadChoiceEq using v(left: PayloadChoice, right: PayloadChoice): Boolean pure { left = right }\n",
    "function payloadChoiceNe using v(left: PayloadChoice, right: PayloadChoice): Boolean pure { left != right }\n",
    "function nodeEq using v(left: Node, right: Node): Boolean pure { left = right }\n",
    "function nodeNe using v(left: Node, right: Node): Boolean pure { left != right }\n",
    "function makeNodeA using v(): Node pure { Node { id: 1 } }\n",
    "function makeNodeB using v(): Node pure { Node { id: 1, next: Node { id: 2 } } }\n",
    "function makeNodeC using v(): Node pure { Node { id: 1, next: Node { id: 3 } } }\n",
    "function convEq using v(left: Int[-5,5], right: Int[-5,5]): Boolean pure { convert<Integer>(left) = convert<Integer>(right) }\n",
    "function convNe using v(left: Int[-5,5], right: Int[-5,5]): Boolean pure { convert<Integer>(left) != convert<Integer>(right) }\n",
    "function makeSmallA using v(): Int[-5,5] pure { -2 }\n",
    "function makeSmallB using v(): Int[-5,5] pure { 3 }\n",
    "function treeEq using v(left: Tree, right: Tree): Boolean pure { left = right }\n",
    "function treeNe using v(left: Tree, right: Tree): Boolean pure { left != right }\n",
    "function makeTreeA using v(): Tree pure { Tree { kids: sequence[] } }\n",
    "function makeTreeB using v(): Tree pure { Tree { kids: sequence[Tree { kids: sequence[] }] } }\n",
    "function makeChoiceA using v(): Choice pure { Choice::First }\n",
    "function makeChoiceB using v(): Choice pure { Choice::Second }\n",
    "function makePayloadChoiceA using v(): PayloadChoice pure { PayloadChoice::Left(1) }\n",
    "function makePayloadChoiceB using v(): PayloadChoice pure { PayloadChoice::Left(2) }\n",
    "function makePayloadChoiceC using v(): PayloadChoice pure { PayloadChoice::Right(1) }\n",
    "function makePairA using v(): Pair pure { Pair(true,false) }\n",
    "function makePairB using v(): Pair pure { Pair(false,true) }\n",
    "function makeFlagA using v(): Flag pure { Flag { flag: true } }\n",
    "function makeFlagB using v(): Flag pure { Flag { flag: false } }\n",
    "function makeOuterA using v(): Outer pure { Outer { inner: Flag { flag: true }, level: 3 } }\n",
    "function makeOuterB using v(): Outer pure { Outer { inner: Flag { flag: true }, level: 4 } }\n",
    "function makeOuterC using v(): Outer pure { Outer { inner: Flag { flag: false }, level: 3 } }\n",
    "function makeSeqA using v(): Sequence<Int[0,9]>[0,4] pure { sequence[1,2,3] }\n",
    "function makeSeqB using v(): Sequence<Int[0,9]>[0,4] pure { sequence[1,2,4] }\n",
    "function makeSeqC using v(): Sequence<Int[0,9]>[0,4] pure { sequence[1,2] }\n",
);

/// Shape, constructor names (the first is compared with itself and with each other).
const SHAPES: [(&str, &[&str]); 9] = [
    ("pair", &["makePairA", "makePairB"]),
    ("flag", &["makeFlagA", "makeFlagB"]),
    ("outer", &["makeOuterA", "makeOuterB", "makeOuterC"]),
    ("seq", &["makeSeqA", "makeSeqB", "makeSeqC"]),
    ("choice", &["makeChoiceA", "makeChoiceB"]),
    (
        "payloadChoice",
        &[
            "makePayloadChoiceA",
            "makePayloadChoiceB",
            "makePayloadChoiceC",
        ],
    ),
    ("node", &["makeNodeA", "makeNodeB", "makeNodeC"]),
    ("tree", &["makeTreeA", "makeTreeB"]),
    ("conv", &["makeSmallA", "makeSmallB"]),
];

const FR018_WORKSPACE_BYTES: u64 = 2 << 20;

fn acquire() -> (CheckedClosureCompilation, CheckedPackageV2) {
    let owner = request_support::request_owner::RequestOwner::with_cancel(
        request_support::request_owner::test_value_limits(),
        filament_exact::Cancel::new(),
        FR018_WORKSPACE_BYTES,
    );
    let exec = owner.fsl_exec();
    let acquisition = acquire_checked_closure(
        CompileUnit {
            source: SourceIdentity::new("agent-ix", "fr018-ledger"),
            package_name: "fr018-ledger".to_owned(),
            path: "fr018-ledger.native",
            bytes: SOURCE.as_bytes(),
        },
        &fsl_model_intake::ModelPackageInput::new(),
        &DependencyInput::default(),
        StageLimits::default(),
        ReplayLimits::default(),
        &exec,
    )
    .expect("original FR-018 source checks and emits");
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    let CheckedPackageV2ReadResult::Admitted(package) = CheckedPackageV2::read(
        acquisition.package().package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) else {
        panic!("exact FR-018 source emission admits");
    };
    (acquisition, *package)
}

/// Evaluate a closed original constructor through the checked package.
fn construct(checked: &fsl_package::CheckedPackage, name: &str) -> Value {
    let owner = request_support::request_owner::RequestOwner::new();
    let evaluation = checked
        .call(
            &QualifiedName::unqualified(name, &owner.bounds, &owner.workspace)
                .expect("constructor name"),
            Vec::new(),
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut owner.eval_context(),
        )
        .expect("original constructor evaluates");
    assert!(evaluation.location.is_none());
    assert!(evaluation.losses.is_empty());
    let FamilyOutcome::Evaluated(Outcome::Completed(value)) = evaluation.outcome else {
        panic!("original constructor completes");
    };
    value
}

#[trace("TC-116", "IT-019-SC-05")]
#[test]
fn composite_equality_cases_match_checked_fsl_results() {
    assert_claim_provenance_and_conversion_descriptors();
    let checked = family_checked(SOURCE);
    for (shape, constructors) in SHAPES {
        for (suffix, equal_operator) in [("Eq", true), ("Ne", false)] {
            let name = format!("{shape}{suffix}");
            let mut pairs = vec![(0, 0)];
            pairs.extend((1..constructors.len()).map(|index| (0, index)));
            for (left_index, right_index) in pairs {
                let left = construct(&checked, constructors[left_index]);
                let right = construct(&checked, constructors[right_index]);
                let expected = (left_index == right_index) == equal_operator;
                let owner = request_support::request_owner::RequestOwner::new();
                let evaluation = checked
                    .call(
                        &QualifiedName::unqualified(name.as_str(), &owner.bounds, &owner.workspace)
                            .expect("checked equality name"),
                        vec![left, right],
                        &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                        &mut owner.eval_context(),
                    )
                    .expect("checked composite equality");
                assert!(
                    matches!(
                        evaluation.outcome,
                        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual)))
                            if actual == expected
                    ),
                    "{name} {left_index}/{right_index}: {:?}",
                    evaluation.outcome
                );
                assert!(evaluation.location.is_none());
                assert!(evaluation.losses.is_empty());
            }
        }
    }
}

/// Keep the source-derived operation and conversion descriptors as generation
/// evidence; the test does not execute generated native code.
fn assert_claim_provenance_and_conversion_descriptors() {
    let (acquisition, package) = acquire();
    let mut nodes = Vec::new();
    let mut items = Vec::new();
    for (shape, _) in SHAPES {
        for (suffix, operator) in [
            ("Eq", EqualityOperatorKind::Equal),
            ("Ne", EqualityOperatorKind::NotEqual),
        ] {
            let node_id = body(&package, &format!("{shape}{suffix}"));
            let Some(CheckedTerm::Application { arguments, .. }) = package.term(&node_id) else {
                panic!("original equality application");
            };
            let operand = |index: usize| {
                let CheckedTerm::Reference { target } = &arguments[index] else {
                    panic!("original equality parameter reference");
                };
                let node = package
                    .resolved_graph()
                    .nodes
                    .iter()
                    .find(|node| &node.node_id == target)
                    .expect("original parameter node");
                match package.term(&node.node_id) {
                    Some(CheckedTerm::Application {
                        arguments: nested, ..
                    }) if shape == "conv" => {
                        let CheckedTerm::Reference { target } = &nested[0] else {
                            panic!("convert operand points to its parameter");
                        };
                        let source = package
                            .resolved_graph()
                            .nodes
                            .iter()
                            .find(|node| &node.node_id == target)
                            .expect("conversion source parameter");
                        EqualityOperandDescriptor::converted(
                            source.semantic_type.clone(),
                            node.semantic_type.clone(),
                        )
                    }
                    _ => EqualityOperandDescriptor::typed(node.semantic_type.clone()),
                }
            };
            let left = operand(0);
            let right = operand(1);
            assert_eq!(
                (
                    left.conversion_target.is_some(),
                    right.conversion_target.is_some()
                ),
                (shape == "conv", shape == "conv"),
                "{shape}: conversion target descriptors follow checked source"
            );
            items.push(CompositeEqualityItem {
                node_id: node_id.clone(),
                operator,
                left,
                right,
            });
            nodes.push(node_id);
        }
    }
    let owner = request_support::request_owner::RequestOwner::new();
    let lowered = package
        .lower(
            &nodes,
            &routed_contract_lowering_profile(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("source-derived equality nodes lower under request bounds");
    let ContractPackageReadResult::Admitted(contract) = ContractPackageWireV1::read_with_source(
        lowered
            .package
            .canonical_bytes()
            .expect("lowered equality contract"),
        CheckedPackageReadLimits::bounded(),
        &ContractDependencies::new(),
        &package,
    )
    .expect("contract authenticates against original source") else {
        panic!("source-derived equality contract admits");
    };
    let positions = nodes
        .iter()
        .cloned()
        .map(|node_id| ContractRequestPosition::DriverItem {
            node_id,
            result_selection: ContractDriverResultSelection::NotApplicable,
        })
        .collect::<Vec<_>>();
    let indices = (0..nodes.len()).collect::<Vec<_>>();
    let output = generate_composite_equality_oracles(
        &contract,
        Some(&package),
        Some(acquisition.context()),
        &positions,
        &indices,
        &items,
        Default::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("source-derived equality generation");
    assert_eq!(output.claim_map.items.len(), nodes.len());
    for node_id in &nodes {
        let claims = output
            .claim_map
            .items
            .iter()
            .filter(|claim| &claim.node_id == node_id)
            .collect::<Vec<_>>();
        let [claim] = claims.as_slice() else {
            panic!("one generated claim for {node_id:?}");
        };
        assert_eq!(
            claim.operation.provenance,
            CompositeOperationProvenance::CallerDeclared {
                blocked_on: UpstreamBlocker::OperationIdentityNotConsumed,
            }
        );
        assert!(matches!(&claim.result, ClaimDisposition::Generated(_)));
    }
}

#[test]
fn changed_operand_descriptor_refuses_without_disturbing_a_sibling() {
    let (acquisition, package) = acquire();
    let nodes = [body(&package, "pairEq"), body(&package, "flagEq")];
    let items = nodes
        .iter()
        .map(|node_id| {
            let Some(CheckedTerm::Application { arguments, .. }) = package.term(node_id) else {
                panic!("original equality application");
            };
            let operand = |index: usize| {
                let CheckedTerm::Reference { target } = &arguments[index] else {
                    panic!("original parameter reference");
                };
                let node = package
                    .resolved_graph()
                    .nodes
                    .iter()
                    .find(|node| &node.node_id == target)
                    .expect("original parameter node");
                EqualityOperandDescriptor::typed(node.semantic_type.clone())
            };
            CompositeEqualityItem {
                node_id: node_id.clone(),
                operator: EqualityOperatorKind::Equal,
                left: operand(0),
                right: operand(1),
            }
        })
        .collect::<Vec<_>>();
    let owner = request_support::request_owner::RequestOwner::new();
    let lowered = package
        .lower(
            &nodes,
            &routed_contract_lowering_profile(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("changed descriptor equality nodes lower under request bounds");
    let ContractPackageReadResult::Admitted(contract) = ContractPackageWireV1::read_with_source(
        lowered.package.canonical_bytes().expect("lowered contract"),
        CheckedPackageReadLimits::bounded(),
        &ContractDependencies::new(),
        &package,
    )
    .expect("the source authenticates its contract") else {
        panic!("the lowered contract admits");
    };
    let positions = nodes
        .iter()
        .cloned()
        .map(|node_id| ContractRequestPosition::DriverItem {
            node_id,
            result_selection: ContractDriverResultSelection::NotApplicable,
        })
        .collect::<Vec<_>>();
    let generate = |items: &[CompositeEqualityItem]| {
        generate_composite_equality_oracles(
            &contract,
            Some(&package),
            Some(acquisition.context()),
            &positions,
            &[0, 1],
            items,
            Default::default(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("composite generation")
    };
    let healthy = generate(&items);
    let mut changed = items.clone();
    let pair_type = items[0].left.source_type.clone();
    let flag_type = items[1].left.source_type.clone();
    changed[1].left = EqualityOperandDescriptor::typed(pair_type.clone());
    let refused = generate(&changed);
    let claim = |output: &filament_contract_codegen::CompositeEqualityOracles,
                 node: &CheckedNodeId| {
        output
            .claim_map
            .items
            .iter()
            .find(|claim| &claim.node_id == node)
            .cloned()
            .expect("one claim per original node")
    };
    assert!(matches!(
        claim(&healthy, &nodes[1]).result,
        ClaimDisposition::Generated(_)
    ));
    assert!(
        matches!(
            claim(&refused, &nodes[1]).result,
            ClaimDisposition::Refused {
                refusal: CompositeEqualityRefusal::OperandTypeMismatch {
                    position: 0,
                    expected,
                    found: Some(found),
                }
            } if expected == pair_type && found == flag_type
        ),
        "changed descriptor refusal: {:?}",
        claim(&refused, &nodes[1]).result
    );
    // Symbols are numbered by claim order; every other field must be unchanged.
    let mut sibling = claim(&refused, &nodes[0]);
    let mut original = claim(&healthy, &nodes[0]);
    for claim in [&mut sibling, &mut original] {
        let ClaimDisposition::Generated(generated) = &mut claim.result else {
            panic!("the healthy sibling generates");
        };
        generated.environment_symbol.clear();
        generated.oracle_symbol.clear();
    }
    assert_eq!(sibling, original);
}

fn family_checked(source: &str) -> fsl_package::CheckedPackage {
    let owner = request_support::request_owner::RequestOwner::new();
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "fr018-ledger"),
        "fr018-ledger.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("original source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original source forms");
    fsl_package::CheckedPackage::link(
        fsl_semantics::check::PackageDeclarations::assemble(
            parsed.source().reference().clone(),
            "fr018-ledger".to_owned(),
            unit,
            fsl_semantics::model::intake::SelectedModels::default(),
            Vec::new(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("original source assembles")
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            filament_semantic_value::checking::CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("original source checks"),
    )
}
