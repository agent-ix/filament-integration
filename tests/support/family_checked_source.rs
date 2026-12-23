// SPDX-License-Identifier: AGPL-3.0-or-later
//! Independently check original operation source through public FSL APIs.
use fsl_replay::spine::{self, CheckedUnit};

/// Check the authored operation source without reusing producer evaluation state.
pub fn checked(source: &str) -> CheckedUnit {
    let owner = crate::support::request_owner::RequestOwner::new();
    let parsed = spine::parse(
        &spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "scalar-operations"),
            path: "scalar-operations.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("original source parses and forms");
    let models = spine::select(
        parsed.value(),
        &fsl_model_intake::ModelPackageInput::default(),
        fsl_semantics::model::accounting::ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original source selections admit");
    spine::check(
        parsed.value(),
        spine::UnitCheckOptions::new(
            "agent-ix/scalar-operations".to_owned(),
            models.value(),
            &spine::DependencyInput::default(),
            spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .expect("original source checks")
    .into_value()
}
