// SPDX-License-Identifier: AGPL-3.0-or-later
//! Independently check original IEEE operation source through public FSL APIs.
use filament_semantic_value::checking::{CheckMode, CheckingLimits};
use fsl_package::CheckedPackage;
use fsl_semantics::{
    check::PackageDeclarations,
    model::intake::SelectedModels,
    value::{DefinitionRole, admit_ieee_profile},
};

/// Check the authored IEEE source with the selected IEEE profile admitted.
pub fn checked(source: &str) -> CheckedPackage {
    let owner = crate::support::request_owner::RequestOwner::new();
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "scalar-operations"),
            path: "scalar-operations.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &fsl_replay::Cancel::new(),
    )
    .expect("original source parses");
    let unit = parsed.value().unit().clone();
    let mut declarations = PackageDeclarations::assemble(
        parsed.value().source().reference().clone(),
        "agent-ix/scalar-operations".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original source assembles");
    declarations.ieee_profile = Some(
        admit_ieee_profile(&[DefinitionRole::IeeeProfile.reference()], &[])
            .expect("the selected IEEE profile admits"),
    );
    CheckedPackage::link(
        declarations
            .check(
                CheckMode::Linked,
                CheckingLimits::default(),
                &fsl_eval::value::S6aRewardEvaluator,
            )
            .expect("original source checks"),
    )
}
