// SPDX-License-Identifier: AGPL-3.0-or-later
//! Actual generated scalar/composite/function execution against checked FSL.

#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/oracle_observation.rs"]
mod oracle_observation;

use filament_contract_codegen::{derive_exact_scalar_items, generate_exact_scalar_oracles};
use filament_contract_ir::{
    read_checked_package, CheckedNodeId, CheckedPackageDispatchResult, CheckedPackageEvidence,
    CheckedPackageReadLimits, CheckedPackageV2, CheckedTerm,
};
use fsl_semantics::model::accounting::ModelNormalizationLimits;
use ix_trace_rs::trace;

/// The actual producer package and its independently read emitted V2 package.
struct Admitted {
    qsl: fsl_replay::spine::CheckedUnit,
    ir: CheckedPackageV2,
}

fn admit(source: &str) -> Admitted {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n{source}"
    );
    let cancel = fsl_replay::Cancel::new();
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
        &fsl_model_intake::package_input(std::iter::empty::<&[u8]>())
            .expect("no selected domain packages"),
        ModelNormalizationLimits::default(),
        &cancel,
    )
    .expect("original empty model selection");
    let checked = fsl_replay::spine::check(
        parsed.value(),
        fsl_replay::spine::UnitCheckOptions::new(
            "agent-ix/oracle-agreement".to_owned(),
            models.value(),
            &fsl_replay::spine::DependencyInput::default(),
            fsl_replay::spine::SpineLimits::default(),
            &cancel,
        ),
    )
    .expect("the source checks");
    let emission = fsl_replay::spine::package(
        checked.value(),
        fsl_replay::spine::PackageEmissionLimits::default(),
        &cancel,
    )
    .expect("the real checked source emits");
    assert!(
        emission.value().emission().omitted().is_empty(),
        "no selected claim is omitted"
    );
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

fn operation_nodes(package: &CheckedPackageV2, identity: &str) -> Vec<CheckedNodeId> {
    let nodes = package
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
        .collect::<Vec<_>>();
    assert!(!nodes.is_empty(), "the real source emits {identity}");
    nodes
}

fn limits() -> filament_exact::ScalarLimits {
    filament_exact::ScalarLimits {
        integer_bits: 1024,
        decimal_digits: 1024,
        scale_expansion: 1024,
        text_input_bytes: 1024,
        text_scalars: 1024,
        normalized_scalars: 1024,
        unit_edges: 1024,
        value_occurrences: 1024,
        work_units: 1024,
        result_units: 1024,
        projection_bytes: 1024,
    }
}

fn boolean_outcome(
    outcome: filament_exact::Outcome<filament_exact::Value>,
) -> filament_exact::Outcome<bool> {
    use filament_exact::{Outcome, Value};
    match outcome {
        Outcome::Completed(Value::Boolean(value)) => Outcome::Completed(value),
        Outcome::Completed(other) => panic!("the authority must return Boolean: {other:?}"),
        Outcome::Undefined(cause) => Outcome::Undefined(cause),
        Outcome::Refused(cause) => Outcome::Refused(cause),
        Outcome::Incomplete(cause) => Outcome::Incomplete(cause),
    }
}

/// A scalar sample; complete family and TC-187 coverage remain Planned until
/// the scalar/composite/function coordinator executes their controls.
#[trace("TC-099")]
#[test]
fn generated_boolean_negation_matches_the_actual_fsl_body() {
    let admitted = admit("function negation using v(): Boolean pure { not false }");
    let nodes = operation_nodes(&admitted.ir, "filament.op.boolean.not");
    let items = derive_exact_scalar_items(&admitted.ir, &nodes)
        .into_iter()
        .map(|item| item.expect("admitted scalar derives"))
        .collect::<Vec<_>>();
    let output = generate_exact_scalar_oracles(&admitted.ir, &items)
        .expect("actual selected source generates");
    let [claim] = output.claim_map.items.as_slice() else {
        panic!("one negation claim")
    };
    let filament_contract_codegen::ClaimDisposition::Generated(generated) = &claim.result else {
        panic!("real negation must generate: {:?}", claim.result);
    };
    let identity = admitted
        .qsl
        .package()
        .checker_record()
        .function_identity("negation")
        .expect("the admitted function identity");
    let body = admitted
        .qsl
        .package()
        .checker_record()
        .checked()
        .functions()
        .function_by_identity(&identity)
        .expect("the admitted function body");
    let mut qsl_meter = filament_exact::Meter::new(limits());
    let qsl = fsl_eval::value::evaluate_closed_with_frame(
        admitted.qsl.package(),
        body.body(),
        body.slots(),
        Vec::new(),
        body.formed_units(),
        &mut qsl_meter,
    )
    .expect("the actual closed FSL body evaluates");
    let filament_eval::FamilyOutcome::Evaluated(qsl_outcome) = qsl.outcome else {
        panic!("the actual FSL body must reach its value family");
    };
    assert!(
        qsl.location.is_none(),
        "completed value has no failure locus"
    );
    let losses = qsl
        .losses
        .into_iter()
        .map(|loss| loss.loss)
        .collect::<Vec<_>>();
    let expected = oracle_observation::snapshot(&boolean_outcome(qsl_outcome), &losses, &qsl_meter);
    let driver = format!(
        r#"
mod oracle_observation;
use filament_exact::{{Meter, ScalarLimits}};
#[test]
fn observe() {{
    let mut meter = Meter::new({:?});
    let actual = filament_exact_scalar_oracles::{}(false, &mut meter)
        .expect("generated operand admission");
    let losses = Vec::<filament_semantic_value::loss::ValueLoss>::new();
    println!("IT019_OBSERVATION {{}}", oracle_observation::snapshot(&actual, &losses, &meter));
}}
"#,
        limits(),
        generated.symbol
    );
    assert_eq!(
        generated_oracle::execute(&output.artifacts, &driver),
        vec![expected]
    );
}

/// A missing scalar bound remains CG's typed generation refusal, even when
/// FSL itself can evaluate the unbounded source. It is not agreement credit.
#[trace("TC-099")]
#[test]
fn unbounded_fsl_integer_source_retains_the_codegen_bound_refusal() {
    let admitted = admit("function unbounded using v(): Integer pure { 4 + 1 }");
    let nodes = operation_nodes(&admitted.ir, "filament.op.integer.add");
    let results = derive_exact_scalar_items(&admitted.ir, &nodes);
    let [Err(filament_contract_codegen::ExactScalarRefusal::RequiresBound { unbounded_type })] =
        results.as_slice()
    else {
        panic!("the unbounded source retains RequiresBound: {results:?}")
    };
    let declared = admitted
        .ir
        .resolved_graph()
        .nodes
        .iter()
        .find(|node| &node.node_id == unbounded_type)
        .expect("the refused type is admitted");
    assert_eq!(declared.node_tag.as_ref(), "scalar_type");
    assert_eq!(declared.semantic_form.as_ref(), "integer");
}

/// The selected operation is observed from the real bounded-parameter call.
/// Full caller and generated-body ledgers remain distinct observations here;
/// this value/occurrence contribution does not claim whole-call accounting parity.
#[trace("TC-099")]
#[test]
fn bounded_integer_source_executes_its_generated_oracle_and_observed_fsl_operation() {
    use filament_exact::{Integer, Meter, Outcome, Value};
    use fsl_eval::value::{ApplicationObservationOptions, CheckedPackageEvaluation};
    use fsl_foundation::QualifiedName;
    use fsl_semantics::model::object_environment::ObjectEnvironment;
    let admitted = admit("function step using v(x: Int[0, 9]): Int[0,10] pure { x + 1 }");
    let nodes = operation_nodes(&admitted.ir, "filament.op.integer.add");
    assert_eq!(
        nodes.len(),
        1,
        "one selected arithmetic operation, not a first-match selection"
    );
    let items = derive_exact_scalar_items(&admitted.ir, &nodes)
        .into_iter()
        .map(|item| item.expect("a genuine bounded-operand source must derive"))
        .collect::<Vec<_>>();
    let generated = generate_exact_scalar_oracles(&admitted.ir, &items)
        .expect("the genuine bounded source generates");
    let [claim] = generated.claim_map.items.as_slice() else {
        panic!("one selected claim")
    };
    assert_eq!(claim.node_id, nodes[0]);
    assert_eq!(
        claim.operation.provenance,
        filament_contract_codegen::OperationProvenance::IrConfirmed
    );
    let filament_contract_codegen::ClaimDisposition::Generated(oracle) = &claim.result else {
        panic!("the source claim must really generate: {:?}", claim.result);
    };
    assert!(
        !oracle.checked_bounds.is_empty(),
        "the source supplies actual checked bounds"
    );
    let key = fsl_foundation::node_wire::node_key_from_json(
        &serde_json::to_value(
            admitted
                .ir
                .structural_key(&nodes[0])
                .expect("the selected compact ID has its reader-verified structural key"),
        )
        .expect("serialize the admitted structural key"),
    )
    .expect("the owner decoder reads the admitted key, without synthesizing an identity");
    let locations = admitted
        .qsl
        .package()
        .checker_record()
        .occurrences()
        .filter(|(node, _, _)| node == &key)
        .map(|(_, _, location)| location.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        locations.len(),
        1,
        "the selected emitted node has one actual source occurrence"
    );
    let mut qsl_meter = Meter::new(limits());
    let observation = admitted.qsl.package().call_observing_applications(
        &QualifiedName::unqualified("step").expect("declared source name"),
        vec![Value::Integer(Integer::from(4_i64))],
        &ObjectEnvironment::default(),
        &mut qsl_meter,
        ApplicationObservationOptions {
            function_case_limit: 1,
            max_events: 16,
            max_size_requests: 16,
        },
    );
    let evaluation = observation
        .evaluation
        .as_ref()
        .expect("the real bounded FSL call executes");
    assert!(!observation.unavailable_imported_call);
    assert!(!observation.function_case_limit_reached);
    assert_eq!(observation.function_evaluations, 1);
    assert!(
        observation.ledger.is_ok(),
        "selected bounded call retains its complete ledger"
    );
    let selected = observation
        .observed
        .iter()
        .filter(|(location, _)| locations.contains(location))
        .map(|(_, value)| value)
        .collect::<Vec<_>>();
    let [Value::Integer(selected_value), Value::Integer(narrowed_value)] = selected.as_slice()
    else {
        panic!("the selected add and its result narrowing complete: {selected:?}");
    };
    assert_eq!(selected_value, &Integer::from(5_i64));
    assert_eq!(narrowed_value, selected_value);
    let filament_eval::FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(returned))) =
        &evaluation.outcome
    else {
        panic!("the typed call must complete: {:?}", evaluation.outcome)
    };
    assert_eq!(returned, selected_value);
    assert!(evaluation.location.is_none());
    assert!(evaluation.losses.is_empty());
    let driver = format!(
        r#"
mod oracle_observation;
use filament_exact::{{Integer, Meter, ScalarLimits}};
#[test]
fn observe() {{
    let mut meter = Meter::new({:?});
    let actual = filament_exact_scalar_oracles::{}(&Integer::from(4_i64), &Integer::from(1_i64), &mut meter)
        .expect("generated operand admission");
    println!("IT019_OBSERVATION {{:?}}", actual);
    let losses = Vec::<filament_semantic_value::loss::ValueLoss>::new();
    println!("IT019_OBSERVATION {{}}", oracle_observation::snapshot(&actual, &losses, &meter));
}}
"#,
        limits(),
        oracle.symbol
    );
    let native = generated_oracle::execute(&generated.artifacts, &driver);
    assert_eq!(
        native.len(),
        2,
        "actual typed outcome and complete body observation"
    );
    assert_eq!(
        native[0],
        format!("{:?}", Outcome::Completed(selected_value.clone()))
    );
    eprintln!(
        "FSL whole call: {:?}; raw meter {:?}; losses {:?}",
        evaluation.outcome, qsl_meter, evaluation.losses
    );
    eprintln!("Generated body whole observation: {}", native[1]);
}

/// This bounded-profile entry has no public per-call profile override. These
/// are real admitted source quantities, not manually assigned node labels.
/// A typed bound refusal is not quantity-oracle agreement credit.
#[trace("TC-099")]
#[test]
fn bounded_scalar_entry_retains_the_real_quantity_value_position_refusals() {
    let admitted = admit(
        "\
        dimension Length;\n\
        unit m : Length = rational(1, 1);\n\
        unit cm : Length = rational(1, 100) * m;\n\
        function qadd using v(a: Quantity<m>, b: Quantity<m>): Quantity<m> pure { a + b }\n\
        function qconvert using v(a: Quantity<cm>): Quantity<m> pure { convert<Quantity<m>>(a) }\n\
        function qless using v(a: Quantity<m>, b: Quantity<m>): Boolean pure { a < b }\n",
    );
    for identity in [
        "filament.op.quantity.add",
        "filament.op.quantity.convert",
        "filament.op.quantity.lt",
    ] {
        let nodes = operation_nodes(&admitted.ir, identity);
        assert_eq!(nodes.len(), 1, "one real {identity} source application");
        let results = derive_exact_scalar_items(&admitted.ir, &nodes);
        let [Err(filament_contract_codegen::ExactScalarRefusal::RequiresBound { unbounded_type })] =
            results.as_slice()
        else {
            panic!("current bounded-profile {identity}: {results:?}")
        };
        let refused_type = admitted
            .ir
            .resolved_graph()
            .nodes
            .iter()
            .find(|node| &node.node_id == unbounded_type)
            .expect("the refused type is in the source graph");
        assert_eq!(refused_type.node_tag.as_ref(), "scalar_type");
        assert!(
            matches!(
                refused_type.semantic_form.as_ref(),
                "unit" | "compound_unit" | "carried_quantity"
            ),
            "the actual quantity endpoint refuses, not a guessed scalar label: {refused_type:?}"
        );
    }
}

#[path = "support/function_agreement.rs"]
mod function_agreement;

/// Complete truth-table and short-circuit native scalar contribution. Source
/// locations remain a separate source-map axis; complete family coverage remains Planned.
#[trace("TC-099")]
#[test]
fn generated_boolean_truth_tables_preserve_typed_values_and_ordered_accounting() {
    for (syntax, identity) in [
        ("and", "filament.op.boolean.and"),
        ("or", "filament.op.boolean.or"),
        ("implies", "filament.op.boolean.implies"),
        ("=", "filament.op.boolean.eq"),
        ("!=", "filament.op.boolean.ne"),
    ] {
        for left in [false, true] {
            for right in [false, true] {
                let admitted = admit(&format!(
                    "function truth using v(): Boolean pure {{ {left} {syntax} {right} }}"
                ));
                let nodes = operation_nodes(&admitted.ir, identity);
                assert_eq!(nodes.len(), 1, "one genuine selected operation");
                let items = derive_exact_scalar_items(&admitted.ir, &nodes)
                    .into_iter()
                    .map(|item| item.expect("Boolean derives from original source"))
                    .collect::<Vec<_>>();
                let output = generate_exact_scalar_oracles(&admitted.ir, &items).unwrap();
                let [claim] = output.claim_map.items.as_slice() else {
                    panic!("one truth claim");
                };
                let filament_contract_codegen::ClaimDisposition::Generated(generated) =
                    &claim.result
                else {
                    panic!("actual Boolean family must generate: {:?}", claim.result);
                };
                let function = admitted
                    .qsl
                    .package()
                    .checker_record()
                    .checked()
                    .functions()
                    .function_by_identity(
                        &admitted
                            .qsl
                            .package()
                            .checker_record()
                            .function_identity("truth")
                            .unwrap(),
                    )
                    .unwrap();
                let mut expected = Vec::new();
                for work in [1024, 0, 1] {
                    let mut allowance = limits();
                    allowance.work_units = work;
                    let mut meter = filament_exact::Meter::new(allowance);
                    let result = fsl_eval::value::evaluate_closed_with_frame(
                        admitted.qsl.package(),
                        function.body(),
                        function.slots(),
                        Vec::new(),
                        function.formed_units(),
                        &mut meter,
                    )
                    .expect("genuine closed Boolean body");
                    let filament_eval::FamilyOutcome::Evaluated(outcome) = result.outcome else {
                        panic!("actual Boolean value family");
                    };
                    let losses = result
                        .losses
                        .into_iter()
                        .map(|loss| loss.loss)
                        .collect::<Vec<_>>();
                    expected.push(oracle_observation::snapshot(
                        &boolean_outcome(outcome),
                        &losses,
                        &meter,
                    ));
                }
                let lazy = matches!(
                    items[0].operation,
                    filament_contract_codegen::ExactScalarOperation::Boolean {
                        right_may_stop: true,
                        ..
                    }
                );
                let arguments = if lazy {
                    format!("{left}, || filament_exact::Outcome::Completed({right})")
                } else {
                    format!("{left}, {right}")
                };
                let driver = format!(
                    r#"
mod oracle_observation;
use filament_exact::{{Meter,ScalarLimits}};
#[test]
fn observe() {{
    for work in [1024,0,1] {{
        let mut allowance = {:?}; allowance.work_units = work;
        let mut meter = Meter::new(allowance);
        let actual = filament_exact_scalar_oracles::{}({},&mut meter).expect("actual admitted Boolean arguments");
        let losses=Vec::<filament_semantic_value::loss::ValueLoss>::new();
        println!("IT019_OBSERVATION {{}}",oracle_observation::snapshot(&actual,&losses,&meter));
    }}
}}
"#,
                    limits(),
                    generated.symbol,
                    arguments
                );
                assert_eq!(
                    generated_oracle::execute(&output.artifacts, &driver),
                    expected,
                    "{left} {syntax} {right}"
                );
            }
        }
    }
}
