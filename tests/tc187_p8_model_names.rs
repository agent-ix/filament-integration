// SPDX-License-Identifier: AGPL-3.0-or-later
//! TC-110: public TC-187 U34/U35 model and source namespace admission.

use filament_contract_ir::{
    CheckedPackageDispatchResult, CheckedPackageEvidence, CheckedPackageReadLimits,
    read_checked_package,
};
use filament_semantic_value::checking::CheckingLimits;
use filament_specification::{TestCase, vectors_of};
use fsl_foundation::SourceIdentity;
use fsl_model_intake::package_input;
use fsl_package::{CheckedPackage, EmitRequest, emit, wire_id::structural_id};
use fsl_semantics::model::intake::ReadFailure;
use fsl_semantics::{
    check::{AssemblyCause, AssemblyRefusal, PackageDeclarations},
    model::{accounting::ModelNormalizationLimits, intake::admit_unit, refusal::ModelRefusalCause},
};
use ix_trace_rs::trace;
use serde_json::{Value, json};

#[path = "support/mod.rs"]
mod support;

fn rational(numerator: i64, denominator: i64) -> filament_exact::Rational {
    let owner = support::request_owner::RequestOwner::new();
    filament_exact::Rational::from_parts(
        &filament_exact::Integer::from(numerator),
        &filament_exact::Integer::from(denominator),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("authored canonical scale admits")
}

const LOCAL: &str = "dimension Time; unit s : Time = rational(1, 1);";
const M: &str = "model M = \"acme/rpc\";";
const RF: &str = "model R = \"acme/rpc\"; model F = \"acme/flow\";";

fn public_row(id: &str) {
    let rows: Vec<_> = vectors_of(TestCase::Tc187)
        .filter(|row| row.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!("one public {id}: {rows:?}")
    };
    let (inputs, expected) = match id {
        "U34" => (
            &[
                "dimension Time",
                "unit ms : Time",
                "model M",
                "base dimension `Rate`",
                "`us`",
                "`target` `us`",
                "`scale` `1000`",
                "f(d: Quantity<ms>)",
                "g(d: Quantity<M::ms>)",
                "unit tick : M::Rate",
                "unit tick : Rate",
                "Length",
                "dimension Area",
                "unit m2",
            ][..],
            &[
                "source `ms` node",
                "ix://acme/rpc/unit/ms",
                "carries no declaration",
                "scalar_type",
                "ModelOwner",
                "distinct",
                "tick",
                "missing-name",
                "at `Rate`",
                "/semantic_graph/nodes/0/owner",
                "ix://acme/rpc/dimension/Length",
                "m2",
            ][..],
        ),
        "U35" => (
            &[
                "dimension Time",
                "model R",
                "model F",
                "root unit `s`",
                "unit tenth : R::Time",
                "dimension Speed = R::Time",
                "unit x : Time",
                "source `Time` removed",
                "Z::Time",
                "R::Speed",
                "second source",
                "two dimensions of identity",
            ][..],
            &[
                "three distinct dimensions",
                "missing-name",
                "at the name",
                "ambiguous-name",
                "invalid_model_binding",
                "conflicting-binding",
                "at intake",
                "later `Dimension.identity`",
            ][..],
        ),
        other => panic!("unassigned public row {other}"),
    };
    for input in inputs {
        assert!(
            row.inputs.contains(input),
            "{id} public input no longer declares {input}: {}",
            row.inputs
        );
    }
    for result in expected {
        assert!(
            row.expected.contains(result),
            "{id} public result no longer declares {result}: {}",
            row.expected
        );
    }
}

// Original native domain input, not an emitted package or owner receipt.
fn document(identity: &str, dimension: &str, root: &str, ms: bool, length: bool) -> Vec<u8> {
    let origin = json!({"generated": {"generatorIdentity": format!("ix://{identity}/namespace-input"), "generatorVersion": "1.0.0", "inputIdentities": [format!("ix://{identity}/namespace-input")]}});
    let dimension_id = format!("ix://{identity}/dimension/{dimension}");
    let root_id = format!("ix://{identity}/unit/{root}");
    let mut dimensions = vec![
        json!({"identity": dimension_id, "name": dimension, "base": true, "terms": [], "origin": origin}),
    ];
    if length {
        dimensions.push(json!({"identity": format!("ix://{identity}/dimension/Length"), "name": "Length", "base": true, "terms": [], "origin": origin}));
    }
    let mut units = vec![
        json!({"identity": root_id, "name": root, "dimension": dimension_id, "scale": "1", "offset": "0", "origin": origin}),
    ];
    if ms {
        units.push(json!({"identity": format!("ix://{identity}/unit/ms"), "name": "ms", "dimension": dimension_id, "target": root_id, "scale": "1000", "offset": "0", "origin": origin}));
    }
    serde_json::to_vec(&json!({
        "contractVersion": "2.0.0", "canonicalization": {"algorithm": "rfc8785-v1"},
        "source": {"identity": format!("ix://{identity}/namespace-input"), "version": "1.0.0", "dialect": "spec-bundle"},
        "package": {"identity": identity, "version": "1.0.0", "mappingVersions": [], "profileVersions": []},
        "occurrences": [], "extensions": [],
        "constructs": [{"kind": {"module": identity, "name": "namespace_anchor"}, "moduleVersion": "1.0.0", "construct": {"identity": "none", "shape": "record", "members": {}, "meaning": "filament.meaning.model.object-type/v1"}}],
        "types": [{"identity": format!("ix://{identity}/NamespaceAnchor"), "displayName": "NamespaceAnchor", "kind": {"module": identity, "name": "namespace_anchor"}, "roles": [], "origin": origin, "constraints": [], "extensions": [], "unknownPolicy": "reject", "supertypes": [], "fields": [], "operations": []}],
        "dimensions": dimensions, "units": units,
    })).expect("native domain input serializes")
}

fn source(body: &str) -> String {
    format!(
        "language \"ix:native\" edition \"1-draft\"; profile v = \"filament.value.complete/v1\"; {body}"
    )
}

fn assemble(
    body: &str,
    documents: &[Vec<u8>],
) -> (String, Result<PackageDeclarations, AssemblyRefusal>) {
    let source = source(body);
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        SourceIdentity::new("agent-ix", "tc110-model-names"),
        "model-names.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("source forms");
    let owner = support::request_owner::RequestOwner::new();
    let input = package_input(
        documents.iter().map(Vec::as_slice),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("domain document identities");
    let models = admit_unit(
        &unit.selections().models,
        &input,
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("genuine native model intake");
    let result = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "agent-ix/tc110-model-names".to_owned(),
        unit,
        models,
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    );
    (source, result)
}

fn emitted(
    body: &str,
    documents: &[Vec<u8>],
    inspect: impl FnOnce(&str, &PackageDeclarations),
) -> Value {
    let (source, assembled) = assemble(body, documents);
    let assembled = assembled.expect("namespace assembly");
    inspect(&source, &assembled);
    let graph = assembled
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("namespace checking");
    let emission = emit(
        &CheckedPackage::link(graph),
        &EmitRequest::new(fsl_package::EmitLimits::new(
            fsl_replay::spine::EMIT_OUTPUT_BYTES_DEFAULT,
        )),
    )
    .expect("native checked emission");
    assert!(emission.omitted().is_empty());
    let bytes = emission.package().bytes();
    let wire: Value = serde_json::from_slice(bytes).expect("emitted JSON");
    let mut evidence = CheckedPackageEvidence::new();
    for feature in wire["lock"]["required_features"]
        .as_array()
        .expect("required features")
    {
        evidence.support_feature(feature.as_str().expect("feature string"));
    }
    for document in documents {
        let value: Value = serde_json::from_slice(document).expect("domain JSON");
        evidence
            .insert_domain_package_document(
                value["package"]["identity"].as_str().expect("identity"),
                document.as_slice(),
            )
            .expect("original document evidence");
    }
    let CheckedPackageDispatchResult::AdmittedV2(admitted) =
        read_checked_package(bytes, CheckedPackageReadLimits::bounded(), &evidence)
    else {
        panic!("strict IR admits original emission");
    };
    // Inspect the owner's resolved document-held identities, retaining original emission above.
    serde_json::to_value(admitted.resolved_graph()).expect("resolved admitted graph view")
}

fn nominal(assembled: &PackageDeclarations, source: &str, name: &str) -> filament_exact::NodeKey {
    let keys: Vec<_> = assembled
        .nominal_spans
        .iter()
        .filter(|(_, span)| &source[span.start..span.end] == name)
        .map(|(key, _)| key.clone())
        .collect();
    let [key] = keys.as_slice() else {
        panic!("one native {name} key: {keys:?}")
    };
    key.clone()
}
fn declared<'a>(wire: &'a Value, name: &str) -> &'a Value {
    let found: Vec<_> = nodes(wire)
        .iter()
        .filter(|node| node["declaration"]["qualified_name"] == json!([name]))
        .collect();
    let [node] = found.as_slice() else {
        panic!("one declared {name}: {found:?}")
    };
    node
}
fn parameter<'a>(wire: &'a Value, function: &str) -> &'a Value {
    let members = declared(wire, function)["body"]["members"]
        .as_array()
        .expect("function members");
    let binding = members
        .iter()
        .find(|member| member["name"] == "parameters")
        .expect("parameter binding");
    let [reference] = binding["value"]["members"]
        .as_array()
        .expect("parameter references")
        .as_slice()
    else {
        panic!("one parameter")
    };
    let found: Vec<_> = nodes(wire)
        .iter()
        .filter(|node| node["node_id"] == reference["target"])
        .collect();
    let [node] = found.as_slice() else {
        panic!("one actual function parameter: {found:?}")
    };
    assert_eq!(node["semantic_form"], "parameter");
    node
}

fn nodes(wire: &Value) -> &[Value] {
    wire["nodes"].as_array().expect("nodes")
}
fn model_node<'a>(wire: &'a Value, identity: &str) -> &'a Value {
    let found: Vec<_> = nodes(wire)
        .iter()
        .filter(|node| {
            node["node_id"]["path"] == json!(["scalar_type", "unit", identity])
                || node["node_id"]["path"] == json!(["scalar_type", "dimension", identity])
        })
        .collect();
    let [node] = found.as_slice() else {
        panic!("one native model node {identity}: {wire}")
    };
    node
}
fn refusal(body: &str, documents: &[Vec<u8>], name: &str) {
    let (source, result) = assemble(body, documents);
    let refused = result.expect_err("missing dimension refuses");
    let [error] = refused.errors() else {
        panic!("one first refusal: {refused:?}")
    };
    assert_eq!(
        error.cause,
        AssemblyCause::UnresolvedQuantityName {
            name: name.to_owned()
        }
    );
    assert_eq!(
        error.cause.catalog_code().to_string(),
        "missing_declaration/missing-name"
    );
    assert_eq!(&source[error.span.start..error.span.end], name);
}

#[trace("TC-110", "FSpec-TC-187", "FSpec-FR-142-AC-19")]
#[test]
fn source_and_model_ms_are_independent_and_tick_uses_model_rate() {
    public_row("U34");
    let docs = [document("acme/rpc", "Rate", "us", true, false)];
    let wire = emitted(
        &format!(
            "{M} {LOCAL} unit ms : Time = rational(1, 1000) * s; unit tick : M::Rate = rational(1, 2) * M::us; function f using v(d: Quantity<ms>): Boolean pure {{ true }} function g using v(d: Quantity<M::ms>): Boolean pure {{ true }}"
        ),
        &docs,
        |source, assembled| {
            let source_ms = assembled
                .units
                .unit(nominal(assembled, source, "ms"))
                .expect("native source ms");
            let model_ms = assembled
                .units
                .units()
                .find(|unit| {
                    serde_json::to_value(structural_id(&unit.key())).expect("unit ID")["path"]
                        == json!(["scalar_type", "unit", "ix://acme/rpc/unit/ms"])
                })
                .expect("native model ms");
            assert_ne!(source_ms.key(), model_ms.key());
            assert_ne!(source_ms.id(), model_ms.id());
            assert_ne!(source_ms.dimension_node(), model_ms.dimension_node());
            assert_eq!(source_ms.canonical().scale(), &rational(1, 1000));
            assert_eq!(model_ms.canonical().scale(), &rational(1000, 1));
            assert_eq!(
                serde_json::to_value(structural_id(&model_ms.root())).expect("model root ID")["path"],
                json!(["scalar_type", "unit", "ix://acme/rpc/unit/us"])
            );
            let tick = nominal(assembled, source, "tick");
            let tick = assembled.units.unit(tick).expect("native tick");
            assert_eq!(
                serde_json::to_value(structural_id(&tick.dimension_node())).expect("dimension ID"),
                json!({"package": "acme/rpc", "path": ["scalar_type", "dimension", "ix://acme/rpc/dimension/Rate"], "ordinal": 0})
            );
            assert_eq!(tick.canonical().scale(), &rational(1, 2));
        },
    );
    let ms = model_node(&wire, "ix://acme/rpc/unit/ms");
    assert!(
        ms.get("declaration").is_none(),
        "model unit carries no source declaration: {ms}"
    );
    assert_eq!(
        ms["owner"],
        json!({"kind": "model", "identity": "acme/rpc", "node": "ix://acme/rpc/unit/ms"})
    );
    assert_eq!(ms["node_id"]["package"], "acme/rpc");
    let local_ms = declared(&wire, "ms");
    assert_eq!(local_ms["node_id"]["path"], json!(["ms"]));
    assert_eq!(
        local_ms["owner"],
        json!({"kind": "source", "authority": "agent-ix", "identity": "tc110-model-names"})
    );
    assert_eq!(ms["semantic_form"], "unit");
    assert_ne!(local_ms["node_id"], ms["node_id"]);
    assert_eq!(parameter(&wire, "f")["semantic_type"], local_ms["node_id"]);
    assert_eq!(parameter(&wire, "g")["semantic_type"], ms["node_id"]);
    refusal(
        &format!("{M} {LOCAL} unit tick : Rate = rational(1, 2) * M::us;"),
        &docs,
        "Rate",
    );
}

#[trace("TC-110", "FSpec-TC-187", "FSpec-FR-142-AC-19")]
#[test]
fn unitless_imported_length_retains_original_first_refusal() {
    public_row("U34");
    let docs = [document("acme/rpc", "Rate", "us", true, true)];
    let (source, result) = assemble(
        &format!("{M} {LOCAL} dimension Area = M::Length ^ 2; unit m2 : Area = rational(1, 1);"),
        &docs,
    );
    let refused = result.expect_err("unitless model Length refuses");
    let [error] = refused.errors() else {
        panic!("one first refusal: {refused:?}")
    };
    assert_eq!(
        error.cause,
        AssemblyCause::UnanchoredBaseDimension {
            dimension: "ix://acme/rpc/dimension/Length".to_owned(),
            unit: "m2".to_owned()
        }
    );
    assert_eq!(
        error.cause.catalog_code().to_string(),
        "missing_declaration/missing-name"
    );
    assert_eq!(&source[error.span.start..error.span.end], M);
    let owner = support::request_owner::RequestOwner::new();
    let input = package_input(
        docs.iter().map(Vec::as_slice),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original model intake");
    let exec = fsl_foundation::exec::Exec::route_root(
        &owner.bounds,
        fsl_foundation::exec::StorageOwner::new(owner.workspace.clone(), "test.workspace_bytes"),
    );
    let compiled = fsl_replay::compile_package(
        fsl_replay::CompileRequest::new(
            fsl_replay::CompileUnit {
                source: SourceIdentity::new("agent-ix", "tc110-model-names"),
                package_name: "agent-ix/tc110-model-names".to_owned(),
                path: "model-names.native",
                bytes: source.as_bytes(),
            },
            &input,
            &fsl_replay::DependencyInput::default(),
            fsl_replay::StageLimits::default(),
            fsl_replay::ReplayLimits::default(),
        ),
        &exec,
    )
    .expect_err("public compiler also refuses unitless Length");
    let fsl_replay::ReplayRefusal::Recompile {
        refusal: native, ..
    } = compiled
    else {
        panic!("native compile refusal: {compiled:?}")
    };
    let fsl_replay::CompileRefusal::Assembly {
        refusal: native_refusal,
    } = *native
    else {
        panic!("first assembly refusal: {native:?}")
    };
    let pairs = native_refusal.iter().collect::<Vec<_>>();
    let [pair] = pairs.as_slice() else {
        panic!("one original model-selection source region: {native_refusal:?}");
    };
    assert_eq!(
        pair.first(),
        error,
        "compiler retains the exact first error"
    );
    let region = pair
        .second()
        .as_ref()
        .expect("original model-selection source region");
    assert_eq!(
        region.start(),
        u64::try_from(error.span.start).expect("source offset")
    );
    assert_eq!(
        region.end(),
        u64::try_from(error.span.end).expect("source offset")
    );
}

#[trace("TC-110", "FSpec-TC-187", "FSpec-FR-142-AC-20")]
#[test]
fn three_time_owners_compose_and_missing_names_remain_missing() {
    public_row("U35");
    let docs = [
        document("acme/rpc", "Time", "s", false, false),
        document("acme/flow", "Time", "s", false, false),
    ];
    let wire = emitted(
        &format!(
            "{RF} {LOCAL} unit tenth : R::Time = rational(1, 10) * R::s; dimension Speed = R::Time ^ -1 * F::Time; function u_local using v(d: Quantity<s>): Boolean pure {{ true }} function u_rpc using v(d: Quantity<R::s>): Boolean pure {{ true }} function u_flow using v(d: Quantity<F::s>): Boolean pure {{ true }}"
        ),
        &docs,
        |source, assembled| {
            let tenth = assembled
                .units
                .unit(nominal(assembled, source, "tenth"))
                .expect("native tenth");
            assert_eq!(
                serde_json::to_value(structural_id(&tenth.dimension_node())).expect("dimension ID"),
                json!({"package": "acme/rpc", "path": ["scalar_type", "dimension", "ix://acme/rpc/dimension/Time"], "ordinal": 0})
            );
            assert_eq!(tenth.canonical().scale(), &rational(1, 10));
            let speed = assembled
                .units
                .dimension(nominal(assembled, source, "Speed"))
                .expect("native composed Speed");
            let owner = support::request_owner::RequestOwner::new();
            let powers: Vec<_> = speed
                .exponents()
                .map(|(key, power)| {
                    (
                        serde_json::to_value(structural_id(&key)).expect("base dimension ID"),
                        power
                            .to_decimal_text(&owner.bounds, &owner.workspace)
                            .expect("power spelling admits")
                            .as_str()
                            .to_owned(),
                    )
                })
                .collect();
            assert_eq!(powers.len(), 2);
            for (package, power) in [("acme/rpc", "-1"), ("acme/flow", "1")] {
                assert!(powers.contains(&(json!({"package": package, "path": ["scalar_type", "dimension", format!("ix://{package}/dimension/Time")], "ordinal": 0}), power.to_owned())), "exact native Speed map: {powers:?}");
            }
        },
    );
    let dimensions = [
        declared(&wire, "Time"),
        model_node(&wire, "ix://acme/rpc/dimension/Time"),
        model_node(&wire, "ix://acme/flow/dimension/Time"),
    ];
    for (index, left) in dimensions.iter().enumerate() {
        for right in &dimensions[index + 1..] {
            assert_ne!(left["node_id"], right["node_id"]);
        }
    }
    let units = [
        declared(&wire, "s"),
        model_node(&wire, "ix://acme/rpc/unit/s"),
        model_node(&wire, "ix://acme/flow/unit/s"),
    ];
    for ((function, unit), dimension) in ["u_local", "u_rpc", "u_flow"]
        .iter()
        .zip(units)
        .zip(dimensions)
    {
        assert_eq!(parameter(&wire, function)["semantic_type"], unit["node_id"]);
        assert_eq!(unit["semantic_type"], dimension["node_id"]);
    }
    for (body, name) in [
        (format!("{RF} unit x : Time = rational(1, 1);"), "Time"),
        (
            format!("{RF} {LOCAL} unit x : Z::Time = rational(1, 1);"),
            "Z::Time",
        ),
        (
            format!("{RF} {LOCAL} unit x : R::Speed = rational(1, 1);"),
            "R::Speed",
        ),
    ] {
        refusal(&body, &docs, name);
    }
    let (source, result) = assemble(&format!("{RF} {LOCAL} dimension Time;"), &docs);
    let refused = result.expect_err("duplicate source Time refuses");
    let [error] = refused.errors() else {
        panic!("one ambiguity: {refused:?}")
    };
    let AssemblyCause::DuplicateQuantityName { name, spans } = &error.cause else {
        panic!("native ambiguity: {error:?}")
    };
    assert_eq!(name, "Time");
    let [first_span, later_span] = spans.as_slice() else {
        panic!("two original Time name spans: {spans:?}")
    };
    assert!(first_span.start < later_span.start);
    assert_eq!(error.span, *later_span);
    for span in spans {
        assert_eq!(&source[span.start..span.end], "Time");
    }
    assert_eq!(
        error.cause.catalog_code().to_string(),
        "ambiguous_declaration/ambiguous-name"
    );
}

#[trace("TC-110", "FSpec-TC-187")]
#[test]
fn duplicate_model_dimension_identity_refuses_conflicting_binding_at_intake() {
    public_row("U35");
    let mut native: Value =
        serde_json::from_slice(&document("acme/rpc", "Time", "s", false, false))
            .expect("native JSON");
    let duplicate = native["dimensions"][0].clone();
    native["dimensions"]
        .as_array_mut()
        .expect("dimensions")
        .push(duplicate);
    let bytes = serde_json::to_vec(&native).expect("duplicate input JSON");
    // FSpec TC-187 U35 (FR-142-AC-20): the duplicate identity refuses
    // `invalid_model_binding`/`conflicting-binding` at intake, at the later
    // `Dimension.identity`, before any unit is assembled.
    let owner = support::request_owner::RequestOwner::new();
    let failure = package_input([bytes.as_slice()], &owner.bounds, &owner.workspace)
        .expect_err("duplicate model identity refuses at package intake");
    let ReadFailure::Refused(refused) = failure else {
        panic!("duplicate model identity should be a refusal: {failure:?}");
    };
    assert_eq!(
        refused.code,
        fsl_foundation::diagnostic::Code::InvalidModelBinding
    );
    let ModelRefusalCause::ConflictingBinding { key, member } = &refused.cause else {
        panic!("native model refusal: {refused:?}")
    };
    assert_eq!(key.package, "acme/rpc");
    assert_eq!(key.node, "ix://acme/rpc/dimension/Time");
    assert!(member.is_some(), "the refusal names the repeated member");
    assert_eq!(
        refused.cause.catalog_code().to_string(),
        "invalid_model_binding/conflicting-binding"
    );
    assert!(
        refused
            .detail
            .contains("agent-ix.semantic-ir.DUPLICATE_IDENTITY at /ir/dimensions/1/identity"),
        "{}",
        refused.detail
    );
}
