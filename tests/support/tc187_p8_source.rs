// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original source lifecycle helpers for the namespace and emission tests.

use crate::support::request_owner::{self, RequestOwner};
use filament_contract_ir::{
    CheckedPackageEvidence, CheckedPackageReadLimits, CheckedPackageV2, CheckedPackageV2ReadResult,
};
use filament_specification::{TestCase, vectors_of};
use fsl_replay::spine::{self, CheckedUnit, FrontEndFailure, ParsedUnitSource};
use serde_json::Value;

/// Complete source language and value profile selections.
pub const HEADER: &str =
    "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n";
/// Original time dimension and millisecond unit declarations.
pub const UNITS: &str =
    "dimension T;\nunit s : T = rational(1, 1);\nunit ms : T = rational(1, 1000) * s;\n";

/// Bind one complete public vector cell without importing a fixture corpus.
pub fn vector(id: &str, input: &str, expected: &str) {
    let rows: Vec<_> = vectors_of(TestCase::Tc187)
        .filter(|row| row.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!("one public TC-187 {id} row: {rows:?}");
    };
    assert_eq!(row.inputs, input, "{id} complete input");
    assert_eq!(row.expected, expected, "{id} complete expectation");
}

/// The one request the source lifecycle below runs under. Emission refuses a
/// cancellation handle other than the one the source was checked with.
fn request() -> RequestOwner {
    static CANCEL: std::sync::LazyLock<filament_exact::Cancel> =
        std::sync::LazyLock::new(filament_exact::Cancel::new);
    RequestOwner::with_cancel(
        request_owner::test_value_limits(),
        CANCEL.clone(),
        request_owner::TEST_WORKSPACE_BYTES,
    )
}

/// Parse and form an original source document, retaining its source identity.
pub fn parsed(name: &str, text: &str) -> ParsedUnitSource {
    let owner = request();
    spine::parse(
        &spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", name),
            path: "tc187-p8.native",
            bytes: text.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("source intake succeeds")
    .into_value()
}

/// Select the original domain inputs and check the retained original source.
pub fn checked(
    parsed: &ParsedUnitSource,
    package_name: &str,
    input: &fsl_model_intake::ModelPackageInput,
) -> Result<CheckedUnit, FrontEndFailure> {
    let owner = request();
    let models = spine::select(
        parsed,
        input,
        fsl_semantics::model::accounting::ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )?;
    spine::check(
        parsed,
        spine::UnitCheckOptions::new(
            package_name.to_owned(),
            models.value(),
            &spine::DependencyInput::default(),
            spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .map(|checked| checked.into_value())
}

/// Link and emit the original checked graph, then strictly admit its bytes.
pub fn emitted(checked: &CheckedUnit, model: Option<(&str, &[u8])>) -> CheckedPackageV2 {
    let owner = request();
    let emission = spine::package(
        checked,
        spine::PackageEmissionLimits::default(),
        &owner.cancel,
    )
    .expect("checked source emits");
    assert!(
        emission.value().emission().omitted().is_empty(),
        "{:?}",
        emission.value().emission().omitted()
    );
    let bytes = emission.value().package().bytes();
    let wire: Value = serde_json::from_slice(bytes).expect("original emitted JSON");
    let mut evidence = CheckedPackageEvidence::new();
    for feature in wire["lock"]["required_features"]
        .as_array()
        .expect("emitted feature inventory")
    {
        evidence.support_feature(feature.as_str().expect("feature string"));
    }
    if let Some((identity, document)) = model {
        evidence
            .insert_domain_package_document(identity, document)
            .expect("original model evidence");
    }
    match CheckedPackageV2::read(bytes, CheckedPackageReadLimits::bounded(), &evidence) {
        CheckedPackageV2ReadResult::Admitted(package) => *package,
        other => panic!("strict IR admission of original emission: {other:?}"),
    }
}
