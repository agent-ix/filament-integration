// SPDX-License-Identifier: AGPL-3.0-or-later
//! Selected FR-021 operation rows; other SC-05 operations remain unqualified.

#[path = "support/family_function_selection.rs"]
mod family_function_selection;
#[path = "support/generated_oracle.rs"]
mod generated_oracle;

use family_function_selection::{body, declared};

use filament_contract_codegen::{
    ClaimDisposition, ContractDriverResultSelection, ContractRequestPosition, EqualityOperatorKind,
    ExactFunctionBody, ExactFunctionDeclaration, ExactFunctionItem, FunctionParameter,
    generate_exact_function_oracles, routed_contract_lowering_profile,
};
use filament_contract_ir::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm, ContractDependencies, ContractPackageReadResult,
    ContractPackageWireV1,
};
use ix_trace_rs::trace;

#[path = "support/family_function_equality_source.rs"]
mod family_function_equality_source;

#[trace("TC-104", "IT-019-SC-05")]
#[test]
fn primitive_and_nominal_function_equality_matches_fresh_fsl_sessions() {
    let owner = support::request_owner::RequestOwner::new();
    let (_, package) = family_function_equality_source::acquire(
        family_function_equality_source::SOURCE.as_bytes(),
    );
    let integers = package
        .resolved_graph()
        .nodes
        .iter()
        .filter(|node| {
            node.node_tag.as_ref() == "scalar_type" && node.semantic_form.as_ref() == "integer"
        })
        .collect::<Vec<_>>();
    let [integer] = integers.as_slice() else {
        panic!("one canonical scalar Integer type");
    };
    let integer = integer.node_id.clone();
    let booleans = package
        .resolved_graph()
        .nodes
        .iter()
        .filter(|node| {
            node.node_tag.as_ref() == "scalar_type" && node.semantic_form.as_ref() == "boolean"
        })
        .collect::<Vec<_>>();
    let [boolean] = booleans.as_slice() else {
        panic!("one canonical scalar Boolean type");
    };
    let boolean = boolean.node_id.clone();
    let names = family_function_equality_source::NAMES;
    let exercise = family_function_equality_source::EXERCISES;
    let declarations = names
        .iter()
        .map(|name| declared(&package, name))
        .collect::<Vec<_>>();
    let bodies = names
        .iter()
        .map(|name| body(&package, name))
        .collect::<Vec<_>>();
    let calls = exercise
        .iter()
        .map(|name| body(&package, name))
        .collect::<Vec<_>>();
    let mut requested = bodies.clone();
    requested.extend(calls.iter().cloned());
    let negate_body = body(&package, "negate");
    let negate_call = body(&package, "exerciseNegate");
    requested.extend([negate_body.clone(), negate_call.clone()]);
    let lowered = package
        .lower(
            &requested,
            &routed_contract_lowering_profile(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("bounded original lowering");
    let contract = match ContractPackageWireV1::read_with_source(
        lowered
            .package
            .canonical_bytes()
            .expect("original canonical lowered contract"),
        CheckedPackageReadLimits::bounded(),
        &ContractDependencies::new(),
        &package,
    )
    .expect("the source authenticates its contract")
    {
        ContractPackageReadResult::Admitted(contract) => contract,
        other => panic!("the actual lowered contract admits: {other:?}"),
    };
    let positions = requested
        .into_iter()
        .map(|node_id| ContractRequestPosition::DriverItem {
            node_id,
            result_selection: ContractDriverResultSelection::NotApplicable,
        })
        .collect::<Vec<_>>();
    let functions = names
        .iter()
        .enumerate()
        .map(|(index, name)| ExactFunctionDeclaration {
            node_id: bodies[index].clone(),
            name: (*name).to_owned(),
            parameters: ["left", "right"]
                .into_iter()
                .map(|name| FunctionParameter {
                    name: name.to_owned(),
                    type_node_id: if index < 2 {
                        boolean.clone()
                    } else if index < 4 {
                        integer.clone()
                    } else {
                        let Some(CheckedTerm::Application { arguments, .. }) =
                            package.term(&bodies[index])
                        else {
                            panic!("actual nominal equality body");
                        };
                        let CheckedTerm::Reference { target } = &arguments[0] else {
                            panic!("actual nominal parameter reference");
                        };
                        let selected = package
                            .resolved_graph()
                            .nodes
                            .iter()
                            .filter(|node| &node.node_id == target)
                            .collect::<Vec<_>>();
                        let [node] = selected.as_slice() else {
                            panic!("one original nominal parameter");
                        };
                        node.semantic_type.clone()
                    },
                })
                .collect(),
            result_type: boolean.clone(),
            body: ExactFunctionBody::CompositeEquality {
                operator: if index % 2 == 0 {
                    EqualityOperatorKind::Equal
                } else {
                    EqualityOperatorKind::NotEqual
                },
            },
            capability_requirements: Vec::new(),
        })
        .collect::<Vec<_>>();
    let items = calls.iter().enumerate().map(|(index, call)| {
        let Some(CheckedTerm::Application { arguments, .. }) = package.term(call) else { panic!("original exercise call"); };
        assert!(matches!(&arguments[0], CheckedTerm::Reference { target } if target == &declarations[index]));
        let argument_node_ids = arguments[1..].iter().map(|argument| match argument {
            CheckedTerm::Reference { target } => target.clone(),
            other => panic!("original call argument reference: {other:?}"),
        }).collect();
        ExactFunctionItem { call_node_id: call.clone(), function: names[index].to_owned(), argument_node_ids }
    }).collect::<Vec<_>>();
    let declaration_positions = (0..names.len()).collect::<Vec<_>>();
    let item_positions = (names.len()..names.len() * 2).collect::<Vec<_>>();
    let output = generate_exact_function_oracles(
        &package,
        &contract,
        &positions,
        &declaration_positions,
        &functions,
        &item_positions,
        &items,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("the selected original function rows generate");
    assert_eq!(output.claim_map.items.len(), names.len());
    // These are requests over original source nodes, not rewritten IR.
    use filament_contract_codegen::ExactFunctionRefusal;
    for boundary in [
        "result",
        "capability",
        "occurrence",
        "duplicate",
        "parameter",
        "arity",
        "ambiguous",
        "declaring-node",
    ] {
        let mut declarations = functions.clone();
        let mut function_positions = declaration_positions.clone();
        let mut requests = vec![items[0].clone(), items[9].clone()];
        let mut requested_positions = vec![item_positions[0], item_positions[9]];
        match boundary {
            "result" => declarations[0].result_type = integer.clone(),
            "parameter" => declarations[0].parameters[1].type_node_id = integer.clone(),
            "arity" => {
                requests[0].argument_node_ids.pop();
            }
            "ambiguous" => declarations[1].name = declarations[0].name.clone(),
            "declaring-node" => {
                declarations.push(declarations[0].clone());
                function_positions.push(declaration_positions[0]);
            }
            "capability" => {
                declarations[0].capability_requirements =
                    vec!["unsupported-equality-capability".to_owned()]
            }
            "occurrence" => {
                requests[0].call_node_id = calls[1].clone();
                requested_positions[0] = item_positions[1];
            }
            "duplicate" => {
                requests.push(items[0].clone());
                requested_positions.push(item_positions[0]);
            }
            _ => unreachable!(),
        }
        let measured = generate_exact_function_oracles(
            &package,
            &contract,
            &positions,
            &function_positions,
            &declarations,
            &requested_positions,
            &requests,
            &owner.bounds,
            &owner.workspace,
        )
        .expect("public source-backed boundary request");
        assert_eq!(
            measured.claim_map.items.len(),
            2,
            "duplicate occurrence collapses without swallowing sibling"
        );
        let refused = measured
            .claim_map
            .items
            .iter()
            .find(|claim| claim.node_id == requests[0].call_node_id)
            .expect("original refused call retained");
        let ClaimDisposition::Refused { refusal } = &refused.result else {
            panic!(
                "{boundary} must retain a typed refusal: {:?}",
                refused.result
            );
        };
        match boundary {
            "parameter" => assert!(matches!(
                refusal,
                ExactFunctionRefusal::SignatureMismatch { .. }
            )),
            "arity" => assert_eq!(
                refusal,
                &ExactFunctionRefusal::ArityMismatch {
                    expected: 2,
                    found: 1
                }
            ),
            "ambiguous" => assert!(
                matches!(refusal, ExactFunctionRefusal::AmbiguousFunctionName { name } if name == "boolEqual")
            ),
            "declaring-node" => assert!(
                matches!(refusal, ExactFunctionRefusal::DuplicateDeclaringNode { node_id } if node_id == &bodies[0])
            ),
            "result" => assert!(matches!(
                refusal,
                ExactFunctionRefusal::SignatureMismatch { .. }
            )),
            "capability" => assert!(
                matches!(refusal, ExactFunctionRefusal::UnsupportedCapability { capability } if capability == "unsupported-equality-capability")
            ),
            "occurrence" => assert!(matches!(refusal, ExactFunctionRefusal::BodyMismatch)),
            "duplicate" => assert_eq!(refusal, &ExactFunctionRefusal::DuplicateRequest),
            _ => unreachable!(),
        }
        let sibling = measured
            .claim_map
            .items
            .iter()
            .find(|claim| claim.node_id == calls[9])
            .expect("healthy nominal sibling retained");
        let original_sibling = output
            .claim_map
            .items
            .iter()
            .find(|claim| claim.node_id == calls[9])
            .expect("original healthy sibling claim");
        assert_eq!(
            sibling, original_sibling,
            "{boundary}: exact sibling claim remains unchanged"
        );
        assert!(
            matches!(sibling.result, ClaimDisposition::Generated(_)),
            "{boundary}: healthy sibling: {:?}",
            sibling.result
        );
    }
    let mut negate_functions = functions.clone();
    negate_functions.push(ExactFunctionDeclaration {
        node_id: negate_body,
        name: "negate".to_owned(),
        parameters: ["left", "right"]
            .into_iter()
            .map(|name| FunctionParameter {
                name: name.to_owned(),
                type_node_id: integer.clone(),
            })
            .collect(),
        result_type: integer,
        body: ExactFunctionBody::Scalar {
            operator: filament_contract_codegen::oracle::operator_catalog::IntegerOperator::Negate,
        },
        capability_requirements: Vec::new(),
    });
    let Some(CheckedTerm::Application { arguments, .. }) = package.term(&negate_call) else {
        panic!("original unary exercise call");
    };
    let negate_item = ExactFunctionItem {
        call_node_id: negate_call.clone(),
        function: "negate".to_owned(),
        argument_node_ids: arguments[1..]
            .iter()
            .map(|term| match term {
                CheckedTerm::Reference { target } => target.clone(),
                other => panic!("original negate argument: {other:?}"),
            })
            .collect(),
    };
    let mut negate_positions = declaration_positions.clone();
    negate_positions.push(names.len() * 2);
    let measured = generate_exact_function_oracles(
        &package,
        &contract,
        &positions,
        &negate_positions,
        &negate_functions,
        &[names.len() * 2 + 1, item_positions[9]],
        &[negate_item, items[9].clone()],
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original unary body generation disposition");
    let refusal = measured
        .claim_map
        .items
        .iter()
        .find(|claim| claim.node_id == negate_call)
        .expect("actual unary call retained");
    assert!(
        matches!(
            refusal.result,
            ClaimDisposition::Refused {
                refusal: ExactFunctionRefusal::UnsupportedOperator { .. }
            }
        ),
        "actual unary operator refusal: {:?}",
        refusal.result
    );
    assert!(matches!(
        measured
            .claim_map
            .items
            .iter()
            .find(|claim| claim.node_id == calls[9])
            .expect("healthy unary sibling retained")
            .result,
        ClaimDisposition::Generated(_)
    ));
    let mut driver = include_str!("support/family_function_equality_observation.rs").to_owned();
    for index in 0..names.len() {
        let claims = output
            .claim_map
            .items
            .iter()
            .filter(|claim| claim.node_id == calls[index])
            .collect::<Vec<_>>();
        let [claim] = claims.as_slice() else {
            panic!("one exact requested call claim");
        };
        let ClaimDisposition::Generated(generated) = &claim.result else {
            panic!("{} must generate: {:?}", names[index], claim.result);
        };
        assert_eq!(generated.function_node_id, declarations[index]);
        driver = driver.replace(&format!("__SYMBOL_{index}__"), &generated.oracle_symbol);
    }
    let driver = driver
        .replace(
            "include!(\"family_function_selection.rs\");",
            include_str!("support/family_function_selection.rs"),
        )
        .replace(
            "include!(\"family_scalar_limits.rs\");",
            include_str!("support/family_scalar_limits.rs"),
        );
    let driver = driver.replace(
        "include!(\"family_function_equality_source.rs\");",
        include_str!("support/family_function_equality_source.rs"),
    );
    let driver = driver.replace(
        "include!(\"family_function_envelope.rs\");",
        include_str!("support/family_function_envelope.rs"),
    );
    let driver = driver.replace(
        "include!(\"request_owner.rs\");",
        include_str!("support/request_owner.rs"),
    );
    assert_eq!(
        generated_oracle::execute(&output.artifacts, &driver),
        ["SC05 function equality: direct checked-source values, source refusals, typed size stop"]
    );
}

#[path = "support/family_checked_source.rs"]
mod family_checked_source;
#[path = "support/mod.rs"]
mod support;

#[trace("TC-104", "IT-019-SC-05")]
#[test]
fn primitive_composite_equality_cases_match_checked_fsl_bodies() {
    use filament_eval::FamilyOutcome;
    use filament_exact::{Outcome, Value};
    use fsl_eval::value::CheckedPackageEvaluation;
    use fsl_foundation::QualifiedName;

    let mut rows = Vec::new();
    for (operator, syntax, answers) in [
        ("Equal", "=", [true, false, false, true]),
        ("NotEqual", "!=", [false, true, true, false]),
    ] {
        for ((left, right), answer) in [
            ("false", "false"),
            ("false", "true"),
            ("true", "false"),
            ("true", "true"),
        ]
        .into_iter()
        .zip(answers)
        {
            rows.push((operator, syntax, left, right, answer));
        }
    }
    for (operator, syntax, answers) in [
        ("Equal", "=", [true, false, false]),
        ("NotEqual", "!=", [false, true, true]),
    ] {
        for ((left, right), answer) in [("3", "3"), ("2", "3"), ("4", "3")]
            .into_iter()
            .zip(answers)
        {
            rows.push((operator, syntax, left, right, answer));
        }
    }
    let mut source =
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n"
            .to_owned();
    for (index, (_, syntax, left, right, _)) in rows.iter().enumerate() {
        source.push_str(&format!(
            "function equality{index} using v(): Boolean pure {{ {left} {syntax} {right} }}\n"
        ));
    }
    let checked_source = family_checked_source::checked(&source);
    let authority = checked_source.package();
    for (index, (_, _, _, _, expected)) in rows.iter().enumerate() {
        let owner = support::request_owner::RequestOwner::new();
        let evaluation = authority
            .call(
                &QualifiedName::unqualified(
                    format!("equality{index}"),
                    &owner.bounds,
                    &owner.workspace,
                )
                .expect("checked equality name"),
                Vec::new(),
                &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                &mut owner.eval_context(),
            )
            .expect("checked equality evaluation");
        assert!(matches!(
            evaluation.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual)))
                if actual == *expected
        ));
        assert!(evaluation.location.is_none());
        assert!(evaluation.losses.is_empty());
    }
}

#[trace("TC-104", "IT-019-SC-05")]
#[test]
fn wrong_typed_equality_input_refuses_and_leaves_healthy_sibling_usable() {
    use filament_eval::{CallFailure, FamilyOutcome};
    use filament_exact::{Integer, Outcome, Value};
    use filament_semantic_value::call::InputRefusal;
    use fsl_eval::value::CheckedPackageEvaluation;
    use fsl_foundation::QualifiedName;

    let source = concat!(
        "language \"ix:native\" edition \"1-draft\";\n",
        "profile v = \"filament.value.complete/v1\";\n",
        "function integer_eq using v(left: Int[0,9], right: Int[0,9]): Boolean pure { left = right }\n",
        "function boolean_eq using v(left: Boolean, right: Boolean): Boolean pure { left = right }\n",
    );
    let checked_source = family_checked_source::checked(source);
    let checked = checked_source.package();
    let wrong_owner = support::request_owner::RequestOwner::new();
    assert!(matches!(
        checked.call(
            &QualifiedName::unqualified(
                "integer_eq".to_owned(),
                &wrong_owner.bounds,
                &wrong_owner.workspace,
            )
            .unwrap(),
            vec![Value::Boolean(true), Value::Integer(Integer::one())],
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut wrong_owner.eval_context(),
        ),
        Err(CallFailure::Input(InputRefusal::WrongValueKind {
            parameter: 0
        }))
    ));

    let sibling = support::request_owner::RequestOwner::new();
    let result = checked
        .call(
            &QualifiedName::unqualified(
                "boolean_eq".to_owned(),
                &sibling.bounds,
                &sibling.workspace,
            )
            .unwrap(),
            vec![Value::Boolean(true), Value::Boolean(true)],
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut sibling.eval_context(),
        )
        .expect("healthy equality sibling remains callable");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));
    assert!(result.location.is_none());
    assert!(result.losses.is_empty());
}
