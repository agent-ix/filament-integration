// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original model inputs and public intake for this selected-model cohort.

use crate::support::request_owner::RequestOwner;
use filament_semantic_value::checking::{CheckMode, CheckingLimits};
use fsl_model_intake::package_input;
use fsl_package::CheckedPackage;
use fsl_package::wire_id::structural_id;
use fsl_semantics::{
    check::{AssemblyRefusal, PackageDeclarations},
    model::{accounting::ModelNormalizationLimits, intake::admit_unit},
};
use serde_json::{Value, json};

pub const HEADER: &str = "language \"ix:native\" edition \"1-draft\"; profile v = \"filament.value.complete/v1\"; model R = \"acme/rpc\"; model F = \"acme/flow\"; dimension Time; unit s : Time = rational(1, 1);";
pub const RF: &str = "dimension R::Time ~ F::Time by 1 R::s = 1000 F::ms;";
pub const RG: &str = "dimension R::Time ~ G::Time by 1 R::s = 1000 G::ms;";

pub fn document(identity: &str, missing_mass_root: bool) -> Vec<u8> {
    let origin = json!({"generated": {"generatorIdentity": format!("ix://{identity}/quantity-input"), "generatorVersion": "1.0.0", "inputIdentities": [format!("ix://{identity}/quantity-input")]}});
    let dim = |name: &str| format!("ix://{identity}/dimension/{name}");
    let dimensions: Vec<_> = ["Time", "Length", "Mass"].into_iter().map(|name| json!({"identity": dim(name), "name": name, "base": true, "terms": [], "origin": origin})).collect();
    let mut units = Vec::new();
    for (name, dimension) in [
        (if identity == "acme/clock" { "ms" } else { "s" }, "Time"),
        ("m", "Length"),
        ("kg", "Mass"),
    ] {
        if missing_mass_root && dimension == "Mass" {
            continue;
        }
        units.push(json!({"identity": format!("ix://{identity}/unit/{name}"), "name": name, "dimension": dim(dimension), "scale": "1", "offset": "0", "origin": origin}));
    }
    if identity != "acme/rpc" {
        let (name, target, scale) = if identity == "acme/clock" {
            ("s", "ms", "1000")
        } else {
            ("ms", "s", "1/1000")
        };
        units.push(json!({"identity": format!("ix://{identity}/unit/{name}"), "name": name, "dimension": dim("Time"), "target": format!("ix://{identity}/unit/{target}"), "scale": scale, "offset": "0", "origin": origin}));
    }
    serde_json::to_vec(&json!({
        "contractVersion": "2.0.0", "canonicalization": {"algorithm": "rfc8785-v1"},
        "source": {"identity": format!("ix://{identity}/quantity-input"), "version": "1.0.0", "dialect": "spec-bundle"},
        "package": {"identity": identity, "version": "1.0.0", "mappingVersions": [], "profileVersions": []},
        "occurrences": [], "extensions": [],
        "constructs": [{"kind": {"module": identity, "name": "quantity_anchor"}, "moduleVersion": "1.0.0", "construct": {"identity": "none", "shape": "record", "members": {}, "meaning": "filament.meaning.model.object-type/v1"}}],
        "types": [{"identity": format!("ix://{identity}/QuantityAnchor"), "displayName": "QuantityAnchor", "kind": {"module": identity, "name": "quantity_anchor"}, "roles": [], "origin": origin, "constraints": [], "extensions": [], "unknownPolicy": "reject", "supertypes": [], "fields": [], "operations": []}],
        "dimensions": dimensions, "units": units,
    })).expect("original domain input serializes")
}

pub fn source(body: &str, clock: bool) -> String {
    let g = if clock {
        "model G = \"acme/clock\";"
    } else {
        ""
    };
    let (selections, declarations) = HEADER
        .split_once(" dimension Time;")
        .expect("original selection boundary");
    format!("{selections} {g} dimension Time;{declarations}\n{body}")
}

pub fn assemble(
    text: &str,
    missing_mass_root: bool,
) -> Result<PackageDeclarations, AssemblyRefusal> {
    let owner = RequestOwner::new();
    assemble_with_owner(text, missing_mass_root, &owner)
}

fn assemble_with_owner(
    text: &str,
    missing_mass_root: bool,
    owner: &RequestOwner,
) -> Result<PackageDeclarations, AssemblyRefusal> {
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "tc113-model-values"),
            path: "model-values.native",
            bytes: text.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("original source parses");
    let unit = parsed.value().unit().clone();
    let documents = [
        document("acme/rpc", false),
        document("acme/flow", missing_mass_root),
        document("acme/clock", false),
    ];
    let input = package_input(
        documents.iter().map(Vec::as_slice),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original model identities");
    let selected = admit_unit(
        &unit.selections().models,
        &input,
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original models admit");
    PackageDeclarations::assemble(
        parsed.value().source().reference().clone(),
        "agent-ix/tc113-model-values".to_owned(),
        unit,
        selected,
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
}

pub fn checked(body: &str, clock: bool) -> CheckedPackage {
    let owner = RequestOwner::new();
    CheckedPackage::link(
        assemble_with_owner(&source(body, clock), false, &owner)
            .expect("original assembly")
            .check(
                CheckMode::Linked,
                CheckingLimits::default(),
                &fsl_eval::value::S6aRewardEvaluator,
                &owner.bounds,
                &owner.workspace,
            )
            .expect("original quantity source checks"),
    )
}

pub fn public_row(id: &str) -> &'static filament_specification::QualificationVector {
    let rows: Vec<_> = filament_specification::vectors_of(filament_specification::TestCase::Tc187)
        .filter(|row| row.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!("one public {id}: {rows:?}");
    };
    row
}

pub fn bind(id: &str, inputs: &[&str], expected: &[&str]) {
    let row = public_row(id);
    for text in inputs {
        assert!(
            row.inputs.contains(text),
            "{id} original input {text}: {}",
            row.inputs
        );
    }
    for text in expected {
        assert!(
            row.expected.contains(text),
            "{id} original expected {text}: {}",
            row.expected
        );
    }
}

pub fn imported_unit<'a>(
    package: &'a PackageDeclarations,
    identity: &str,
    name: &str,
) -> &'a filament_semantic_value::unit::Unit {
    package
        .units
        .units()
        .find(|unit| {
            let actual: Value =
                serde_json::to_value(structural_id(&unit.key())).expect("actual original ID");
            actual["path"]
                == json!([
                    "scalar_type",
                    "unit",
                    format!("ix://{identity}/unit/{name}")
                ])
        })
        .expect("original imported unit")
}
