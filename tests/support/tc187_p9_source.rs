// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original quantity source acquisition and public closed-body observations.

use std::collections::BTreeMap;

use filament_contract_codegen::{derive_exact_scalar_items, generate_exact_scalar_oracles};
use filament_contract_ir::{
    CheckedNodeId, CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2,
    CheckedPackageV2ReadResult, CheckedTerm,
};
use filament_exact::{Meter, NodeKey, ScalarLimits};
use filament_semantic_value::unit::UnitGraph;
use filament_specification::{vectors_of, TestCase};
use fsl_replay::spine::{self, CheckedUnit};
use fsl_semantics::check::PackageDeclarations;
use fsl_semantics::model::intake::SelectedModels;

const UNITS: &str = "dimension Distance; unit m : Distance = rational(1, 1); unit cm : Distance = rational(1, 100) * m; dimension Duration; unit s : Duration = rational(1, 1);";

/// Borrow and bind the selected public vector facts.
pub fn bind(id: &str, inputs: &[&str], expected: &[&str]) {
    let mut rows = vectors_of(TestCase::Tc187).filter(|row| row.id == id);
    let row = rows.next().expect("public quantity vector");
    assert!(rows.next().is_none(), "unique vector {id}");
    for fact in inputs {
        assert!(row.inputs.contains(fact), "{id}: {}", row.inputs);
    }
    for fact in expected {
        assert!(row.expected.contains(fact), "{id}: {}", row.expected);
    }
}

/// Checked original source with its admitted nominal unit graph.
pub struct Original {
    functions: String,
    declarations: String,
    /// Original parsed expression trees, retained for public binder evaluation.
    #[allow(
        dead_code,
        reason = "only binder-boundary tests inspect original forms"
    )]
    pub expressions: BTreeMap<String, fsl_forms::Expression>,
    /// Original checked package; never reconstructed from a test body.
    pub package: CheckedUnit,
    /// Unit graph admitted from the original source declarations.
    pub units: UnitGraph,
    /// Genuine declaration keys indexed by their original source names.
    pub keys: BTreeMap<String, NodeKey>,
}

/// Parse, assemble and check the complete original source.
pub fn original(functions: &str) -> Original {
    original_with("", functions)
}

/// Check original functions with additional original unit declarations.
pub fn original_with(extra: &str, functions: &str) -> Original {
    let source = source_text(extra, functions);
    let cancel = fsl_replay::Cancel::new();
    let parsed = spine::parse(
        &spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "quantity-operations"),
            path: "quantity-operations.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &cancel,
    )
    .expect("original quantity source parses");
    let forms = parsed.value().unit().clone();
    let expressions = forms
        .forms()
        .iter()
        .filter_map(|form| match form.form() {
            fsl_forms::DeclarationForm::Function(function) => {
                Some((function.name.clone(), function.body.clone()))
            }
            _ => None,
        })
        .collect();
    let declarations = PackageDeclarations::assemble(
        parsed.value().source().reference().clone(),
        "agent-ix/quantity-operations".to_owned(),
        forms,
        SelectedModels::default(),
        Vec::new(),
    )
    .expect("original units assemble");
    let units = declarations.units.clone();
    let keys = declarations
        .nominal_spans
        .iter()
        .map(|(key, span)| (source[span.start..span.end].to_owned(), key.clone()))
        .collect();
    let models = spine::select(
        parsed.value(),
        &fsl_model_intake::ModelPackageInput::default(),
        fsl_semantics::model::accounting::ModelNormalizationLimits::default(),
        &cancel,
    );
    let package = spine::check(
        parsed.value(),
        spine::UnitCheckOptions::new(
            "agent-ix/quantity-operations".to_owned(),
            models.expect("original selections admit").value(),
            &spine::DependencyInput::default(),
            spine::SpineLimits::default(),
            &cancel,
        ),
    )
    .expect("original quantity source checks")
    .into_value();
    Original {
        functions: functions.to_owned(),
        declarations: extra.to_owned(),
        expressions,
        package,
        units,
        keys,
    }
}

/// Small quantity limits with independently selected integer and work ceilings.
pub fn limits(integer_bits: u64, work_units: u64) -> ScalarLimits {
    ScalarLimits {
        integer_bits,
        decimal_digits: 0,
        scale_expansion: 0,
        text_input_bytes: 0,
        text_scalars: 0,
        normalized_scalars: 0,
        unit_edges: 0,
        value_occurrences: 2,
        work_units,
        result_units: 1,
        projection_bytes: 0,
    }
}

/// Generous limits for evaluating operands whose own cost is not under test.
fn operand_limits() -> ScalarLimits {
    ScalarLimits {
        unit_edges: 16,
        value_occurrences: 16,
        result_units: 16,
        ..limits(1024, 1024)
    }
}

/// Evaluate the original closed body or its actual left checked child.
pub fn evaluate(
    original: &Original,
    name: &str,
    equality_child: bool,
    limits: ScalarLimits,
) -> (filament_eval::Evaluation, Meter) {
    evaluate_denied(original, name, equality_child, limits, None)
}

/// Evaluate as [`evaluate`], optionally denying one named charge occurrence.
pub fn evaluate_denied(
    original: &Original,
    name: &str,
    equality_child: bool,
    limits: ScalarLimits,
    denial: Option<filament_exact::InjectedDenial>,
) -> (filament_eval::Evaluation, Meter) {
    let graph = original.package.package().checker_record();
    let identity = graph
        .function_identity(name)
        .expect("original function identity");
    let function = graph
        .checked()
        .functions()
        .function_by_identity(&identity)
        .expect("original function");
    let node = if equality_child {
        let children = function.body().children();
        let [left, _] = children.as_slice() else {
            panic!("original equality has two children");
        };
        *left
    } else {
        function.body()
    };
    let mut meter = denied_meter(limits, denial);
    let evaluation = fsl_eval::value::evaluate_closed_with_frame(
        original.package.package(),
        node,
        function.slots(),
        Vec::new(),
        function.formed_units(),
        &mut meter,
    )
    .expect("original closed body evaluates");
    (evaluation, meter)
}

fn denied_meter(limits: ScalarLimits, denial: Option<filament_exact::InjectedDenial>) -> Meter {
    let meter = Meter::new(limits);
    match denial {
        Some(denial) => meter.with_injected_denial(denial),
        None => meter,
    }
}

/// Compare real generated symbols to fresh original checked operations.
pub fn generation(
    original: &Original,
    cases: &[(&str, bool, ScalarLimits)],
    integer_bound_refusals: &[&str],
    compound_result_refusals: &[&str],
) -> usize {
    generation_core(
        original,
        cases,
        integer_bound_refusals,
        compound_result_refusals,
        None,
    )
}

/// Execute original quantity cases while both sides deny one named charge occurrence.
#[allow(
    dead_code,
    reason = "only the targets that deny a named charge use this entry point"
)]
pub fn generation_denied(
    original: &Original,
    cases: &[(&str, bool, ScalarLimits)],
    denial: filament_exact::InjectedDenial,
) -> usize {
    generation_core(original, cases, &[], &[], Some(denial))
}

fn generation_core(
    original: &Original,
    cases: &[(&str, bool, ScalarLimits)],
    integer_bound_refusals: &[&str],
    compound_result_refusals: &[&str],
    denial: Option<filament_exact::InjectedDenial>,
) -> usize {
    use filament_contract_codegen::{ClaimDisposition, ExactScalarRefusal, OperationProvenance};
    let emission = spine::package(
        &original.package,
        spine::PackageEmissionLimits::default(),
        &fsl_replay::Cancel::new(),
    )
    .expect("original quantity source emits");
    assert!(
        emission.value().emission().omitted().is_empty(),
        "{:?}",
        emission.value().emission().omitted()
    );
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    let package = match CheckedPackageV2::read(
        emission.value().package().bytes(),
        CheckedPackageReadLimits::bounded(),
        &evidence,
    ) {
        CheckedPackageV2ReadResult::Admitted(package) => package,
        other => panic!("original quantity IR admits: {other:?}"),
    };
    let mut nodes = BTreeMap::new();
    let mut items = Vec::new();
    for (name, child, _) in cases {
        if nodes.contains_key(name) {
            continue;
        }
        let body = super::family_function_selection::body(&package, name);
        let node = if *child {
            let Some(CheckedTerm::Application { arguments, .. }) = package.term(&body) else {
                panic!("original equality application");
            };
            let [CheckedTerm::Reference { target }, _] = arguments.as_slice() else {
                panic!("original quantity child reference: {arguments:?}");
            };
            target.clone()
        } else {
            body
        };
        let mut results = derive_exact_scalar_items(&package, std::slice::from_ref(&node));
        assert_eq!(results.len(), 1);
        match results.pop().expect("one derived operation") {
            Ok(item) => {
                assert!(!integer_bound_refusals.contains(name));
                items.push(item);
            }
            Err(ExactScalarRefusal::RequiresBound { unbounded_type }) => {
                assert!(
                    integer_bound_refusals.contains(name),
                    "unexpected bound refusal: {name}"
                );
                let refused = package
                    .resolved_graph()
                    .nodes
                    .iter()
                    .find(|node| node.node_id == unbounded_type)
                    .expect("actual refused graph type");
                assert_eq!(refused.node_tag.as_ref(), "scalar_type");
                assert_eq!(refused.semantic_form.as_ref(), "integer");
                eprintln!("{name}: RequiresBound on genuine scalar_type/integer exponent; generated agreement Planned");
            }
            Err(other) => panic!("{name}: unexpected derivation refusal: {other:?}"),
        }
        for computed in computed_operations(&package, &node) {
            if items.iter().any(|item| item.node_id == computed) {
                continue;
            }
            let mut derived = derive_exact_scalar_items(&package, std::slice::from_ref(&computed));
            match derived.pop().expect("one derived computed operand") {
                Ok(item) => items.push(item),
                Err(other) => panic!("{name}: computed operand derivation refusal: {other:?}"),
            }
        }
        nodes.insert(*name, node);
    }
    let authority = self::original_with(&original.declarations, &original.functions);
    let output =
        generate_exact_scalar_oracles(&package, &items).expect("quantity generation boundary");
    assert!(output.claim_map.blocked.is_empty());
    assert_eq!(output.claim_map.items.len(), items.len());
    let mut driver = format!(
        r#"
mod oracle_observation;
use filament_exact::{{Meter,Outcome,Quantity,Value,ScalarLimits}};
use filament_semantic_value::quantity::UnitTable;
fn lift<T>(outcome: Outcome<T>,value:impl FnOnce(T)->Value)->Outcome<Value> {{ match outcome {{ Outcome::Completed(v)=>Outcome::Completed(value(v)),Outcome::Undefined(v)=>Outcome::Undefined(v),Outcome::Refused(v)=>Outcome::Refused(v),Outcome::Incomplete(v)=>Outcome::Incomplete(v) }} }}
fn carried_observation(outcome: Outcome<(filament_semantic_value::quantity::Conversion, filament_exact::CarriedQuantityType)>,unit:filament_exact::UnitId)->(Outcome<Value>,Vec<filament_semantic_value::loss::ValueLoss>) {{
    use filament_semantic_value::{{loss::ValueLoss,quantity::ConvertedValue}};
    match outcome {{
        Outcome::Completed((conversion,_))=>match conversion.value() {{
            ConvertedValue::Exact(exact)=>(Outcome::Completed(Value::Quantity(Quantity::new(exact.clone(),unit))),Vec::new()),
            ConvertedValue::Decimal(result)=>(Outcome::Completed(Value::Quantity(Quantity::new(result.value().normalized().to_rational(),unit))),result.loss().cloned().map(ValueLoss::Decimal).into_iter().collect()),
            ConvertedValue::Integer{{value,loss}}=>(Outcome::Completed(Value::Quantity(Quantity::new(filament_exact::Rational::from_integer(value.value().clone()),unit))),loss.clone().map(ValueLoss::Decimal).into_iter().collect()),
        }},
        Outcome::Undefined(v)=>(Outcome::Undefined(v),Vec::new()),
        Outcome::Refused(v)=>(Outcome::Refused(v),Vec::new()),
        Outcome::Incomplete(v)=>(Outcome::Incomplete(v),Vec::new()),
    }}
}}
#[test]
fn observe() {{ let graph={}; let table=UnitTable::declared(&graph);
"#,
        native_units(original)
    );
    let header = std::mem::take(&mut driver);
    let mut calls = String::new();
    let mut functions = String::new();
    let mut expected = Vec::new();
    for (name, child, limits) in cases {
        if integer_bound_refusals.contains(name) {
            continue;
        }
        let claims = output
            .claim_map
            .items
            .iter()
            .filter(|claim| claim.node_id == nodes[name])
            .collect::<Vec<_>>();
        let [claim] = claims.as_slice() else {
            panic!("one exact original claim: {name}");
        };
        if compound_result_refusals.contains(name) {
            assert!(
                matches!(&claim.result, ClaimDisposition::Refused {
                refusal: ExactScalarRefusal::ResultTypeMismatch {
                    expected: filament_contract_codegen::ScalarForm::Unit, found,
                }
            } if found.as_deref()==Some("compound_unit")),
                "{name}: {:?}",
                claim.result
            );
            eprintln!("{name}: ResultTypeMismatch expected Unit, found compound_unit; generated agreement Planned");
            continue;
        }
        let ClaimDisposition::Generated(generated) = &claim.result else {
            panic!("{name}: {:?}", claim.result);
        };
        assert_eq!(claim.operation.provenance, OperationProvenance::IrConfirmed);
        let graph = authority.package.package().checker_record();
        let identity = graph.function_identity(name).expect("original identity");
        let function = graph
            .checked()
            .functions()
            .function_by_identity(&identity)
            .expect("original function");
        let operation = if *child {
            let children = function.body().children();
            assert_eq!(children.len(), 2);
            children[0]
        } else {
            function.body()
        };
        let operands = operation.children();
        let item = items
            .iter()
            .find(|item| item.node_id == nodes[name])
            .expect("derived original item");
        let carried = matches!(
            item.operation,
            filament_contract_codegen::ExactScalarOperation::CarriedQuantityConversion { .. }
        );
        let conversion = carried
            || matches!(
                item.operation,
                filament_contract_codegen::ExactScalarOperation::QuantityConversion
            );
        let comparison = matches!(
            item.operation,
            filament_contract_codegen::ExactScalarOperation::QuantityComparison { .. }
        );
        assert_eq!(operands.len(), if conversion { 1 } else { 2 });
        let mut arguments = Vec::new();
        let mut preparation = String::new();
        let mut formed = 0_usize;
        driver.push_str("{\n");
        for (index, operand) in operands.into_iter().enumerate() {
            let mut input_meter = Meter::new(operand_limits());
            let input = fsl_eval::value::evaluate_closed_with_frame(
                authority.package.package(),
                operand,
                function.slots(),
                Vec::new(),
                function.formed_units(),
                &mut input_meter,
            )
            .expect("authentic literal operand");
            assert!(input.losses.is_empty());
            let filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(value)) =
                input.outcome
            else {
                panic!("closed operand completes");
            };
            if !input_meter.admitted_charges().is_empty() {
                // A computed operand is charged on the operation's own meter, so each of
                // its operations runs through its own generated symbol before the claim.
                let Some(CheckedTerm::Application {
                    arguments: root_arguments,
                    ..
                }) = package.term(&nodes[name])
                else {
                    panic!("{name}: original operation application");
                };
                let CheckedTerm::Reference { target } = &root_arguments[index] else {
                    panic!("{name}: computed operand reference");
                };
                let prepared = prepare_operand(
                    &package,
                    target,
                    operand,
                    &|node| {
                        let mut leaf_meter = Meter::new(operand_limits());
                        let leaf = fsl_eval::value::evaluate_closed_with_frame(
                            authority.package.package(),
                            node,
                            function.slots(),
                            Vec::new(),
                            function.formed_units(),
                            &mut leaf_meter,
                        )
                        .expect("authentic leaf operand");
                        let filament_eval::FamilyOutcome::Evaluated(
                            filament_exact::Outcome::Completed(value),
                        ) = leaf.outcome
                        else {
                            panic!("leaf operand completes");
                        };
                        value
                    },
                    &|id| {
                        let claim = output
                            .claim_map
                            .items
                            .iter()
                            .find(|claim| &claim.node_id == id)
                            .expect("a claim for every computed operand");
                        let ClaimDisposition::Generated(generated) = &claim.result else {
                            panic!("computed operand does not generate: {:?}", claim.result);
                        };
                        generated.symbol.clone()
                    },
                    &mut preparation,
                    &mut formed,
                );
                arguments.push(format!(
                    "scope.resolve(&{prepared}).expect(\"formed operand unit\")"
                ));
                continue;
            }
            match value {
                filament_exact::Value::Quantity(quantity) => {
                    if let Some(key) = quantity.unit().declared_key() {
                        // The emitted declared quantity type must join the original FSL key.
                        assert!(package
                            .resolved_graph()
                            .nodes
                            .iter()
                            .any(|node| same_key(&node.node_id, key)));
                        driver.push_str(&format!("let input{index}=Quantity::new({},filament_exact::UnitId::declared({})); let arg{index}=table.resolve(&input{index}).expect(\"original operand unit\");\n",native_rational(quantity.magnitude()),native_key(key)));
                    } else {
                        panic!("computed operands are replayed, not transported");
                    }
                    arguments.push(format!("arg{index}"));
                }
                filament_exact::Value::Integer(integer) => {
                    driver.push_str(&format!("let arg{index}:filament_exact::Integer={:?}.parse().expect(\"original exponent\");\n",integer.to_string()));
                    arguments.push(format!("&arg{index}"));
                }
                other => panic!("original quantity operand: {other:?}"),
            }
        }
        let (evaluation, meter) = evaluate_denied(&authority, name, *child, *limits, denial);
        let filament_eval::FamilyOutcome::Evaluated(outcome) = evaluation.outcome else {
            panic!("original quantity operation family");
        };
        let losses = evaluation
            .losses
            .into_iter()
            .map(|loss| loss.loss)
            .collect::<Vec<_>>();
        expected.push(super::oracle_observation::snapshot(
            &outcome, &losses, &meter,
        ));
        if conversion {
            let unit_id = match operation.value_type() {
                filament_exact::ValueType::Quantity(unit_id) => unit_id.clone(),
                filament_exact::ValueType::CarriedQuantity(target) => target.unit().clone(),
                other => panic!("conversion result type: {other:?}"),
            };
            let key = unit_id
                .declared_key()
                .expect("exact declared conversion target");
            driver.push_str(&format!("let target=filament_semantic_value::quantity::IdentifiedUnit::new(table.get(filament_exact::UnitId::declared({})).expect(\"original target\").clone()).expect(\"admitted target identity\");\n",native_key(key)));
            arguments.push("&target".to_owned());
        }
        let native_denial = denial.map_or_else(String::new, |denial| {
            format!(
                ".with_injected_denial(filament_exact::InjectedDenial{{point:filament_exact::ChargePoint::{:?},occurrence:std::num::NonZeroU64::new({}).expect(\"occurrence\")}})",
                denial.point, denial.occurrence
            )
        });
        driver.push_str(&format!("let mut meter=Meter::new({limits:?}){native_denial}; let mut scope=filament_semantic_value::quantity::UnitScope::new(&table);\nlet (actual,losses):(Outcome<Value>,Vec<filament_semantic_value::loss::ValueLoss>)='case: {{\n{preparation}"));
        if comparison {
            driver.push_str(&format!("let actual=filament_exact_scalar_oracles::{}({},&mut meter).expect(\"generated comparison\"); (lift(actual,Value::Boolean),Vec::new())\n",generated.symbol,arguments.join(",")));
        } else if carried {
            driver.push_str(&format!("let actual=filament_exact_scalar_oracles::{}({},&mut meter).expect(\"generated carried conversion\"); carried_observation(actual,target.id())\n",generated.symbol,arguments.join(",")));
        } else if conversion {
            driver.push_str(&format!("let actual=filament_exact_scalar_oracles::{}({},&mut meter).expect(\"generated conversion\"); (lift(actual,Value::Quantity),Vec::new())\n",generated.symbol,arguments.join(",")));
        } else {
            driver.push_str(&format!("let (actual,identified)=filament_exact_scalar_oracles::{}({},&mut meter).expect(\"generated arithmetic\"); if let Outcome::Completed(ref quantity)=actual {{ assert_eq!(quantity.unit(),&identified.id()); }} (lift(actual,Value::Quantity),Vec::new())\n",generated.symbol,arguments.join(",")));
        }
        driver.push_str("};\n");
        driver.push_str("println!(\"IT019_OBSERVATION {}\",oracle_observation::snapshot(&actual,&losses,&meter)); }\n");
        // Each observation is its own function so a long case list never shares one stack frame.
        let number = expected.len();
        functions.push_str(&format!("#[allow(unused_variables)]\nfn case_{number}(graph:&filament_semantic_value::unit::UnitGraph,table:&UnitTable){{\n{driver}}}\n"));
        calls.push_str(&format!("case_{number}(&graph,&table);\n"));
        driver.clear();
    }
    driver = format!("{header}{calls}}}\n{functions}");
    if expected.is_empty() {
        return 0;
    }
    let actual = super::generated_oracle::execute(&output.artifacts, &driver);
    assert_eq!(
        actual, expected,
        "complete original FSL/native quantity observations"
    );
    actual.len()
}

/// Carry each component of an already admitted structural key into the native caller.
fn native_key(key: &NodeKey) -> String {
    let segments = key
        .path()
        .iter()
        .map(|segment| match segment {
            filament_exact::PathSegment::Text(text) => {
                format!("filament_exact::PathSegment::Text({text:?}.to_owned())")
            }
            filament_exact::PathSegment::Node(node) => {
                format!("filament_exact::PathSegment::Node({})", native_key(node))
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "filament_exact::NodeKey::new({:?},vec![{segments}],{}).expect(\"transported admitted key\")",
        key.package(),
        key.ordinal()
    )
}

/// Re-admit genuine producer-owned nominal metadata with the owner's public constructors.
fn native_units(original: &Original) -> String {
    use filament_semantic_value::unit::NominalUnitForm;
    let mut driver = String::from("{ use filament_semantic_value::unit::{NominalDeclaration,DimensionNode,UnitNode,UnitGraph}; let mut dimensions=std::collections::BTreeMap::new(); let mut units=std::collections::BTreeMap::new();");
    let table = filament_semantic_value::quantity::UnitTable::declared(&original.units);
    for node in original
        .keys
        .values()
        .filter_map(|key| table.nominal_node(key))
    {
        let declaration = format!(
            "NominalDeclaration {{ qualified_declaration:vec![{}],preimage:vec!{:?} }}",
            node.declaration
                .qualified_declaration
                .iter()
                .map(|part| format!("{part:?}.to_owned()"))
                .collect::<Vec<_>>()
                .join(","),
            node.declaration.preimage
        );
        let key = native_key(&node.key);
        match &node.form {
            NominalUnitForm::Dimension { base, terms } => {
                let terms = terms
                    .iter()
                    .map(|(key, power)| {
                        format!(
                            "({}, {:?}.parse().expect(\"original exponent\"))",
                            native_key(key),
                            power.to_string()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let constructor = if *base { "checked" } else { "checked_derived" };
                driver.push_str(&format!("dimensions.insert({key},DimensionNode::{constructor}(vec![{terms}],{declaration}).expect(\"original dimension metadata\"));"));
            }
            NominalUnitForm::Unit {
                dimension,
                target,
                scale,
                offset,
            } => {
                let target = target.as_ref().map_or_else(
                    || "None".to_owned(),
                    |key| format!("Some({})", native_key(key)),
                );
                driver.push_str(&format!("units.insert({key},UnitNode::checked({},{target},{},{},{declaration}).expect(\"original unit metadata\"));",native_key(dimension),native_rational(scale),native_rational(offset)));
            }
        }
    }
    driver.push_str(
        "UnitGraph::from_checked_nodes(&dimensions,&units).expect(\"original nominal graph\") }",
    );
    driver
}

fn same_key(id: &filament_contract_ir::CheckedNodeId, key: &NodeKey) -> bool {
    use filament_contract_ir::CheckedNodePathSegment;
    use filament_exact::PathSegment;
    let path = key.path();
    id.package.as_ref() == key.package()
        && id.ordinal == key.ordinal()
        && id.path.len() == path.len()
        && id
            .path
            .iter()
            .zip(&path)
            .all(|(left, right)| match (left, right) {
                (CheckedNodePathSegment::Name(left), PathSegment::Text(right)) => {
                    left.as_ref() == right
                }
                (CheckedNodePathSegment::Node(left), PathSegment::Node(right)) => {
                    same_key(left, right)
                }
                _ => false,
            })
}

/// Check the independently required small root-unit operation schedule.
pub fn assert_ledger(meter: &Meter, read_bits: &[u64], retained: bool) {
    use filament_exact::ChargePoint;
    let charge = |point, integer_bits, value_occurrences| {
        self::charge(point, integer_bits, None, None, value_occurrences)
    };
    let mut expected = read_bits
        .iter()
        .enumerate()
        .map(|(index, bits)| {
            charge(
                ChargePoint::UnitIdentityRead,
                Some(*bits),
                Some(u64::try_from(index + 1).expect("small operand count")),
            )
        })
        .collect::<Vec<_>>();
    expected.push(charge(ChargePoint::UnitRationalArithmetic, Some(4), None));
    expected.push(charge(ChargePoint::UnitTargetDomain, None, None));
    if retained {
        expected.push(charge(ChargePoint::UnitResultRetain, None, Some(1)));
    }
    accounting(
        meter,
        &expected,
        [
            4,
            0,
            0,
            u64::try_from(read_bits.len()).expect("small reads"),
            u64::try_from(expected.len()).expect("small ledger"),
            u64::from(retained),
        ],
    );
}

fn native_rational(value: &filament_exact::Rational) -> String {
    format!("filament_exact::Rational::new({:?}.parse().expect(\"original numerator\"),{:?}.parse().expect(\"original denominator\")).expect(\"original rational\")",value.numerator().to_string(),value.denominator().to_string())
}

/// Compare complete owner charge records without projecting away any amount.
pub fn assert_charges(meter: &Meter, expected: &[filament_exact::AdmittedCharge]) {
    assert_eq!(meter.admitted_charges(), expected);
}

/// Construct a complete independent event expectation for the quantity ledger.
pub fn charge(
    point: filament_exact::ChargePoint,
    bits: Option<u64>,
    digits: Option<u64>,
    edges: Option<u64>,
    occurrences: Option<u64>,
) -> filament_exact::AdmittedCharge {
    filament_exact::AdmittedCharge {
        point,
        integer_bits: bits,
        decimal_digits: digits,
        unit_edges: edges,
        value_occurrences: occurrences,
        scale_expansion: None,
        text_input_bytes: None,
        text_scalars: None,
        normalized_scalars: None,
    }
}
/// Check ordered records and all ten counters against independently selected totals.
pub fn accounting(meter: &Meter, events: &[filament_exact::AdmittedCharge], totals: [u64; 6]) {
    use filament_exact::LimitKind;
    assert_charges(meter, events);
    for kind in LimitKind::ALL {
        let expected = match kind {
            LimitKind::IntegerBits => totals[0],
            LimitKind::DecimalDigits => totals[1],
            LimitKind::UnitEdges => totals[2],
            LimitKind::ValueOccurrences => totals[3],
            LimitKind::WorkUnits => totals[4],
            LimitKind::ResultUnits => totals[5],
            LimitKind::ScaleExpansion
            | LimitKind::TextInputBytes
            | LimitKind::TextScalars
            | LimitKind::NormalizedScalars
            | LimitKind::ProjectionBytes
            | LimitKind::LiveOccurrences => 0,
        };
        assert_eq!(meter.consumed(kind), expected, "{kind:?}");
    }
}

/// Original source text shared by admitted and statically refused operation controls.
pub fn source_text(extra: &str, functions: &str) -> String {
    let source = format!("language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n{UNITS}\n{extra}\n{functions}");
    source
}

/// The checked-package nodes of the quantity operations computed beneath `root`, operands first.
fn computed_operations(package: &CheckedPackageV2, root: &CheckedNodeId) -> Vec<CheckedNodeId> {
    let mut found = Vec::new();
    let Some(CheckedTerm::Application { arguments, .. }) = package.term(root) else {
        return found;
    };
    for argument in arguments {
        let CheckedTerm::Reference { target } = argument else {
            continue;
        };
        if matches!(package.term(target), Some(CheckedTerm::Application { .. })) {
            found.extend(computed_operations(package, target));
            found.push(target.clone());
        }
    }
    found
}

/// Run a computed operand's operations through their own generated symbols on the case's meter;
/// the returned name is the native quantity in `scope`, or the case stops there.
fn prepare_operand(
    package: &CheckedPackageV2,
    ir: &CheckedNodeId,
    node: filament_checked::node::CheckedNode<'_>,
    leaf: &dyn Fn(filament_checked::node::CheckedNode<'_>) -> filament_exact::Value,
    symbol: &dyn Fn(&CheckedNodeId) -> String,
    out: &mut String,
    count: &mut usize,
) -> String {
    use filament_checked::node::NodeKind;
    *count += 1;
    let id = *count;
    let children = node.children();
    let computed = matches!(
        node.kind(),
        NodeKind::QuantityPower(_, _) | NodeKind::Quantity(..)
    );
    if !computed {
        let filament_exact::Value::Quantity(quantity) = leaf(node) else {
            panic!("prepared leaf is a quantity literal");
        };
        let key = quantity
            .unit()
            .declared_key()
            .expect("prepared leaf uses a declared unit");
        out.push_str(&format!(
            "let q{id}=Quantity::new({},filament_exact::UnitId::declared({}));\n",
            native_rational(quantity.magnitude()),
            native_key(key)
        ));
        return format!("q{id}");
    }
    let Some(CheckedTerm::Application { arguments, .. }) = package.term(ir) else {
        panic!("computed operand application");
    };
    let operand = |position: usize, out: &mut String, count: &mut usize| {
        let CheckedTerm::Reference { target } = &arguments[position] else {
            panic!("computed operand argument reference");
        };
        prepare_operand(
            package,
            target,
            children[position],
            leaf,
            symbol,
            out,
            count,
        )
    };
    let call = match node.kind() {
        NodeKind::QuantityPower(_, _) => {
            let base = operand(0, out, count);
            let filament_exact::Value::Integer(exponent) = leaf(children[1]) else {
                panic!("power exponent is an Integer");
            };
            out.push_str(&format!(
                "let exp{id}:filament_exact::Integer={:?}.parse().expect(\"original exponent\");\n",
                exponent.to_string()
            ));
            format!(
                "filament_exact_scalar_oracles::{}(scope.resolve(&{base}).expect(\"prepared base\"),&exp{id},&mut meter)",
                symbol(ir)
            )
        }
        _ => {
            let left = operand(0, out, count);
            let right = operand(1, out, count);
            format!(
                "filament_exact_scalar_oracles::{}(scope.resolve(&{left}).expect(\"prepared left\"),scope.resolve(&{right}).expect(\"prepared right\"),&mut meter)",
                symbol(ir)
            )
        }
    };
    out.push_str(&format!("let (outcome{id},unit{id})={call}.expect(\"generated computed operand\"); let q{id}=match outcome{id} {{ Outcome::Completed(q)=>{{ scope.form(unit{id}); q }}, other=>break 'case (lift(other,Value::Quantity),Vec::new()) }};\n"));
    format!("q{id}")
}
