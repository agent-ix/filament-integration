// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original protocol-stage equality candidate, without function-body reconstruction.
#[path = "support/family_scalar_limits.rs"]
mod family_scalar_limits;
#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/oracle_observation.rs"]
mod oracle_observation;
#[path = "support/fsl_root.rs"]
mod support;
use filament_contract_codegen::{
    ClaimDisposition, CompositeEqualityItem, ContractDriverResultSelection,
    ContractRequestPosition, EqualityOperandDescriptor, EqualityOperatorKind,
};
use filament_contract_ir::{
    CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2, CheckedPackageV2ReadResult,
    CheckedTerm, ContractDependencies, ContractPackageReadResult, ContractPackageWireV1,
};
use filament_eval::FamilyOutcome;
use filament_exact::{ChargePoint, Integer, LimitKind, Meter, Outcome, Value};
use generated_oracle::cargo_command;

use ix_trace_rs::trace;

#[trace("TC-105", "IT-019-SC-05")]
#[test]
fn original_protocol_finish_equality_retains_its_source_occurrence() {
    for (operator, syntax, answer) in [
        (EqualityOperatorKind::Equal, "=", true),
        (EqualityOperatorKind::NotEqual, "!=", false),
    ] {
        compare_protocol_finish(operator, syntax, answer);
    }
}

fn compare_protocol_finish(operator: EqualityOperatorKind, syntax: &str, answer: bool) {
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
    let producer = checked(&source, &model);
    let emitted = fsl_package::emit(
        &producer,
        &fsl_package::EmitRequest::new(fsl_package::EmitLimits::new(
            fsl_replay::spine::EMIT_OUTPUT_BYTES_DEFAULT,
        )),
    )
    .expect("original protocol equality emits");
    assert!(emitted.omitted().is_empty());
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    evidence.support_feature("filament.protocol.finite-global/v1");
    evidence
        .insert_domain_package_document("acme/orders", model.as_slice())
        .expect("original model evidence");
    let CheckedPackageV2ReadResult::Admitted(package) = CheckedPackageV2::read(
        emitted.package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) else {
        panic!("genuine protocol equality emission admits");
    };
    let equality = package
        .resolved_graph()
        .nodes
        .iter()
        .filter(|node| node.semantic_form.as_ref() == "binary")
        .collect::<Vec<_>>();
    let [equality] = equality.as_slice() else {
        panic!("one original protocol equality occurrence: {equality:?}");
    };
    let CheckedTerm::Application { arguments, .. } = &equality.body else {
        panic!("actual protocol equality application");
    };
    assert_eq!(arguments.len(), 2);
    let operand = |index: usize| {
        let CheckedTerm::Reference { target } = &arguments[index] else {
            panic!("original protocol binder reference");
        };
        let nodes = package
            .resolved_graph()
            .nodes
            .iter()
            .filter(|node| &node.node_id == target)
            .collect::<Vec<_>>();
        let [node] = nodes.as_slice() else {
            panic!("one actual protocol binder");
        };
        EqualityOperandDescriptor::typed(node.semantic_type.clone())
    };
    let item = CompositeEqualityItem {
        node_id: equality.node_id.clone(),
        operator,
        left: operand(0),
        right: operand(1),
    };
    let acquisition = fsl_replay::compile_admitted(fsl_replay::CompileRequest::new(
        fsl_replay::CompileUnit {
            source: fsl_replay::SourceIdentity::new("agent-ix", "protocol-equality"),
            package_name: "agent-ix/protocol-equality".to_owned(),
            path: "protocol-equality.native",
            bytes: source.as_bytes(),
        },
        &fsl_model_intake::package_input([model.as_slice()]).expect("original model intake"),
        &fsl_replay::DependencyInput::default(),
        Default::default(),
        Default::default(),
    ))
    .expect("actual protocol source context");
    assert!(package
        .type_invariant_form_rows()
        .is_some_and(<[_]>::is_empty));
    assert_eq!(
        acquisition.package().bytes(),
        emitted.package().bytes(),
        "independent original acquisition retains the genuine emission"
    );
    for original in [
        filament_contract_codegen::core::ir::original_encoding::encode_original_package_bytes(
            &package,
        )
        .expect("complete original core encoding"),
        filament_contract_codegen::oracle::equality::encode_original_package(&package)
            .expect("complete original equality encoding")
            .into_bytes(),
    ] {
        assert_eq!(original.as_slice(), emitted.package().bytes());
        assert_eq!(original.as_slice(), acquisition.context().package_bytes());
    }
    let lowered = package.lower(
        std::slice::from_ref(&item.node_id),
        &filament_contract_codegen::routed_contract_lowering_profile(),
    );
    let contract = match ContractPackageWireV1::read_with_source(
        lowered
            .package
            .canonical_bytes()
            .expect("original protocol equality lowering"),
        CheckedPackageReadLimits::bounded(),
        &ContractDependencies::new(),
        &package,
    )
    .expect("authentic original protocol contract")
    {
        ContractPackageReadResult::Admitted(contract) => contract,
        other => panic!("actual protocol contract admits: {other:?}"),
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
    )
    .expect("actual protocol equality generation");
    let [claim] = output.claim_map.items.as_slice() else {
        panic!("one actual protocol equality claim");
    };
    let ClaimDisposition::Generated(generated) = &claim.result else {
        panic!("original protocol equality disposition: {:?}", claim.result);
    };
    let checked = checked(&source, &model);
    let protocol = checked
        .checker_record()
        .checked()
        .protocol("Inspect")
        .expect("original checked protocol");
    let [slot] = protocol.slots().bodies() else {
        panic!("one original finish body");
    };
    let (finish_node, _) = protocol.finish().expect("actual finish identity");
    assert_eq!(slot.node(), finish_node);
    let correspondence = package
        .checked_term_data()
        .expect("original protocol term data")
        .protocol_locations
        .iter()
        .filter(|row| row.application == equality.node_id)
        .collect::<Vec<_>>();
    let [correspondence] = correspondence.as_slice() else {
        panic!("one original protocol equality location");
    };
    assert_eq!(
        package
            .protocol_location(
                &correspondence.application,
                &correspondence.occurrence,
                correspondence.term_ordinal,
                1024
            )
            .expect("actual retained occurrence"),
        *correspondence
    );
    assert!(correspondence.location.path.is_empty());
    match (
        &correspondence.location.origin,
        &slot.body().root().location().origin,
    ) {
        (
            filament_contract_ir::CheckedProtocolLocationOrigin::TypeDeclaration { name: emitted },
            filament_semantic_value::location::ExpressionOwner::TypeDeclaration { name: checked },
        ) => assert_eq!(emitted.as_ref(), checked.as_str()),
        other => panic!("original protocol body location correspondence: {other:?}"),
    }
    let scopes = protocol.slots().scopes();
    let input_slot = scopes
        .binders()
        .iter()
        .position(|binder| binder.name() == "input")
        .expect("original model input binder");
    assert!(
        scopes.readers()[input_slot].1.is_empty(),
        "the compared finish does not read the unbound model input"
    );
    let outcome_slot = scopes
        .binders()
        .iter()
        .position(|binder| binder.name() == "outcome")
        .expect("original outcome binder slot");
    let checker = checked.checker_record();
    let identity = checker
        .function_identity("makePair")
        .expect("actual constructor");
    let function = checker
        .checked()
        .functions()
        .function_by_identity(&identity)
        .expect("actual constructor body");
    let mut input_meter = Meter::new(family_scalar_limits::limits(1024));
    let input = fsl_eval::value::evaluate_closed_with_frame(
        &checked,
        function.body(),
        function.slots(),
        Vec::new(),
        function.formed_units(),
        &mut input_meter,
    )
    .expect("original source constructor");
    assert!(input.location.is_none());
    assert!(input.losses.is_empty());
    let FamilyOutcome::Evaluated(Outcome::Completed(input)) = input.outcome else {
        panic!("original source constructor completes");
    };
    let Value::Composite(composite) = &input else {
        panic!("original constructor returns its tuple");
    };
    assert!(matches!(
        composite.slots(),
        [
            filament_exact::FieldValue::Present(Value::Boolean(true)),
            filament_exact::FieldValue::Present(Value::Boolean(false))
        ]
    ));
    let filament_exact::ValueType::Composite(owner_key) =
        scopes.binders()[outcome_slot].value_type()
    else {
        panic!("original finish binder nominal owner");
    };
    assert_eq!(composite.declaration(), owner_key);
    assert!(scopes.binders()[outcome_slot].value_type().admits(&input));
    assert_eq!(slot.slot_names()[outcome_slot], "outcome");
    let mut expected = vec![format!("source input: {input:?}")];
    let mut driver = format!(
        r#"
mod oracle_observation;
use filament_exact::{{Value,Meter,Outcome,ScalarLimits}};
fn lift(outcome: Outcome<bool>)->Outcome<Value> {{ match outcome {{ Outcome::Completed(v)=>Outcome::Completed(Value::Boolean(v)), Outcome::Undefined(v)=>Outcome::Undefined(v), Outcome::Refused(v)=>Outcome::Refused(v), Outcome::Incomplete(v)=>Outcome::Incomplete(v) }} }}
#[test]
fn observe() {{
let model: &[u8]=&{model:?};
let source={source:?};
let models=fsl_model_intake::package_input([model]).expect("original model input");
let acquired=fsl_replay::acquire_checked_closure(fsl_replay::CompileUnit {{source:fsl_replay::SourceIdentity::new("agent-ix","protocol-equality"), package_name:"agent-ix/protocol-equality".to_owned(),path:"protocol-equality.native",bytes:source.as_bytes()}},&models,&fsl_replay::DependencyInput::default(),Default::default(),Default::default()).expect("original source constructor acquisition");
"#
    );
    // The native input is the same original source constructor result transported
    // through the public checked-call interface, never a reconstructed owner key.
    driver.push_str(r#"
let mut evidence=filament_contract_model::CheckedPackageEvidence::new();
evidence.support_feature("filament.value.complete/v1");
evidence.support_feature("filament.protocol.finite-global/v1");
evidence.insert_domain_package_document("acme/orders",model).unwrap();
let filament_contract_model::CheckedPackageV2ReadResult::Admitted(package)=filament_contract_model::CheckedPackageV2::read(acquired.package().package().bytes(),filament_contract_model::CheckedPackageReadLimits::bounded(),&evidence) else {panic!("source package");};
let declarations=package.resolved_graph().nodes.iter().filter(|node|node.declaration.as_ref().is_some_and(|decl|decl.qualified_name.iter().map(AsRef::as_ref).eq(["makePair"]))).collect::<Vec<_>>();
let [declaration]=declarations.as_slice() else {panic!("original constructor declaration");};
let key=acquired.context().wire_graph().key(&declaration.node_id).expect("actual source constructor key");
let handle=acquired.handle();
let owner=fsl_replay::LibraryName::new(package.name().to_owned()).unwrap();
let selection=handle.lookup_callable(&owner,&key).unwrap();
let filament_exact::ValueType::Composite(declaration_key)=selection.signature().result() else {panic!("actual constructor result nominal type");};
let declaration=handle.nominal_declaration(&selection,declaration_key).expect("actual source declaration metadata");
assert_eq!(declaration.form(),fsl_replay::NominalDeclarationForm::Tuple);
let shape=declaration.members().iter().enumerate().map(|(index,member)| match member {
fsl_replay::NominalDeclarationMember::TuplePosition{position,value_type} => {assert_eq!(*position,index);value_type.clone()},
_=>panic!("source tuple position") }).collect::<Vec<_>>();
let input=filament_exact::tuple(&shape,declaration.key().clone(),vec![Value::Boolean(true),Value::Boolean(false)]).expect("public construction from actual owner metadata");
println!("IT019_OBSERVATION source input: {:?}",input);
"#);
    for work in [1024, 0, 1] {
        let mut frame = vec![None; scopes.binders().len()];
        frame[outcome_slot] = Some(input.clone());
        let mut meter = Meter::new(family_scalar_limits::limits(work));
        let current = fsl_semantics::model::object_environment::ObjectEnvironment::new(
            filament_semantic_value::object_closure::ObjectClosure::default(),
        );
        let evaluation = fsl_eval::value::evaluate_protocol_slot(
            &checked,
            slot.body(),
            frame,
            &current,
            &mut meter,
        )
        .expect("original public finish slot evaluation");
        let FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
            panic!("original nominal equality value family");
        };
        assert!(evaluation.losses.is_empty());
        if work == 1024 {
            assert!(
                matches!(outcome, Outcome::Completed(Value::Boolean(actual)) if actual == answer)
            );
            assert!(evaluation.location.is_none());
            assert_eq!(
                meter
                    .admitted_charges()
                    .iter()
                    .map(|charge| charge.point)
                    .collect::<Vec<_>>(),
                [
                    ChargePoint::EqualityPlanForm,
                    ChargePoint::EqualityPlan,
                    ChargePoint::EqualityPair,
                    ChargePoint::EqualityPair,
                    ChargePoint::EqualityPair,
                    ChargePoint::EqualityResultRetain,
                ]
            );
            for kind in LimitKind::ALL {
                let expected = match kind {
                    LimitKind::WorkUnits => 11,
                    LimitKind::ValueOccurrences => 3,
                    LimitKind::ResultUnits => 1,
                    _ => 0,
                };
                assert_eq!(meter.consumed(kind), expected, "{kind:?}");
            }
        } else {
            assert!(
                matches!(&outcome, Outcome::Incomplete(stop) if stop.limit_kind == LimitKind::WorkUnits && stop.limit == work && stop.consumed == 0 && stop.next_charge == Integer::from(6_u64) && stop.charge_point == ChargePoint::EqualityPlanForm),
                "actual original slot stop: {outcome:?}"
            );
            assert_eq!(
                evaluation.location.as_ref(),
                Some(slot.body().root().location())
            );
            assert!(meter.admitted_charges().is_empty());
            for kind in LimitKind::ALL {
                assert_eq!(meter.consumed(kind), 0);
            }
        }
        expected.push(oracle_observation::snapshot(
            &outcome,
            &Vec::<filament_semantic_value::loss::ValueLoss>::new(),
            &meter,
        ));
        driver.push_str(&format!(r#"{{ let prepared=filament_composite_equality_oracles::{}(Some(acquired.context())).unwrap(); let mut meter=Meter::new({:?}); let actual=lift(filament_composite_equality_oracles::{}(&prepared,&input,&input,&mut meter)); println!("IT019_OBSERVATION {{}}",oracle_observation::snapshot(&actual,&Vec::<filament_semantic_value::loss::ValueLoss>::new(),&meter)); }}"#,generated.environment_symbol,family_scalar_limits::limits(work),generated.oracle_symbol));
    }
    driver.push('}');
    assert_eq!(
        generated_oracle::execute_with(
            &output.artifacts,
            &driver,
            &format!(
                "fsl-model-intake = {{ {} }}\n",
                filament_contract_codegen::FSL_REPLAY_DEPENDENCY_SOURCE
            ),
        ),
        expected
    );
}

fn checked(source: &str, model: &[u8]) -> fsl_package::CheckedPackage {
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "protocol-equality"),
        "protocol-equality.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("original protocol source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original protocol forms");
    let models = fsl_semantics::model::intake::admit_unit(
        &unit.selections().models,
        &fsl_model_intake::package_input([model]).expect("actual model input"),
        Default::default(),
    )
    .expect("original model selection");
    fsl_package::CheckedPackage::link(
        fsl_semantics::check::PackageDeclarations::assemble(
            parsed.source().reference().clone(),
            "agent-ix/protocol-equality".to_owned(),
            unit,
            models,
            Vec::new(),
        )
        .expect("original protocol assembly")
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            Default::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("original protocol checks"),
    )
}
