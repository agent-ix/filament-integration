// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original model-owned enum equality evaluated through the checked FSL route.

#[path = "support/mod.rs"]
mod support;

use filament_eval::FamilyOutcome;
use filament_exact::{Outcome, Value};
use filament_specification::{ACME_COLORS_COMPARISON_SOURCE, ACME_COLORS_DOMAIN_PACKAGE};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_model_intake::package_input;
use fsl_semantics::model::accounting::ModelNormalizationLimits;
use ix_trace_rs::trace;

#[trace("TC-102", "IT-019-SC-05")]
#[test]
fn model_owned_enum_equality_preserves_all_source_outcomes() {
    let document = ACME_COLORS_DOMAIN_PACKAGE.as_bytes();
    let owner = support::request_owner::RequestOwner::new();
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "enum-comparison"),
            path: "enum-comparison.native",
            bytes: ACME_COLORS_COMPARISON_SOURCE.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("the FSpec native source parses");
    let models = fsl_replay::spine::select(
        parsed.value(),
        &package_input([document], &owner.bounds, &owner.workspace)
            .expect("the colors model has its declared identity"),
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("the FSpec colors model admits");
    let checked = fsl_replay::spine::check(
        parsed.value(),
        fsl_replay::spine::UnitCheckOptions::new(
            "agent-ix/enum-comparison".to_owned(),
            models.value(),
            &fsl_replay::spine::DependencyInput::default(),
            fsl_replay::spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .expect("the unit checks");
    let package = checked.value().package();
    for (name, expected) in [
        ("redEqualsRed", true),
        ("redEqualsGreen", false),
        ("redDiffersFromRed", false),
        ("redDiffersFromGreen", true),
    ] {
        let evaluation = package
            .call(
                &QualifiedName::unqualified(name.to_owned(), &owner.bounds, &owner.workspace)
                    .expect("checked function name"),
                Vec::new(),
                &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
                &mut owner.eval_context(),
            )
            .expect("checked enum comparison");
        assert!(
            matches!(
                evaluation.outcome,
                FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(actual)))
                    if actual == expected
            ),
            "{name}: {:?}",
            evaluation.outcome
        );
        assert!(evaluation.location.is_none());
        assert!(evaluation.losses.is_empty());
    }
}
