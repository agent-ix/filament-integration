// SPDX-License-Identifier: AGPL-3.0-or-later
//! Independently check original operation source through public FSL APIs.
use filament_semantic_value::checking::CheckingLimits;
use fsl_package::CheckedPackage;
use fsl_semantics::{check::PackageDeclarations, model::intake::SelectedModels};

/// Check the authored operation source without reusing producer evaluation state.
pub fn checked(source: &str) -> CheckedPackage {
    let parsed = fsl_cst::parse(
        fsl_foundation::SourceIdentity::new("agent-ix", "scalar-operations"),
        "scalar-operations.native",
        source.as_bytes(),
        fsl_cst::Limits::default(),
    )
    .expect("original source parses");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("original source forms");
    CheckedPackage::link(
        PackageDeclarations::assemble(
            parsed.source().reference().clone(),
            "agent-ix/scalar-operations".to_owned(),
            unit,
            SelectedModels::default(),
            Vec::new(),
        )
        .expect("original source assembles")
        .check(CheckingLimits::default())
        .expect("original source checks"),
    )
}
