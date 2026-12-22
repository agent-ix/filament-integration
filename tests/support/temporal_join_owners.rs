// SPDX-License-Identifier: AGPL-3.0-or-later
//! Explicit owner fixture preparation shared by the join and limit targets.
//!
//! Evaluation happens here, outside the bridge under test.

#![allow(dead_code)] // Each target uses a different subset of these helpers.

use filament_eval::CallFailure;
use filament_integration::temporal::ValidatedTlProjection;
use filament_mltl::tl::wire::OwnerLimits;
use filament_mltl::{
    contract_ir::{self, MappingSelection, ValidatedMappedResult},
    report::{self, ResultRelationInput, ValidatedTemporalResult},
};
use fsl_eval::temporal::evidence::{EvaluatedEvidence, EvidencePackage};
use fsl_package::BarePackage;
use crate::support::request_owner::RequestOwner;

/// Lowercase hexadecimal spelling of owner bytes, as the records write them.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Evaluation is explicit fixture preparation, never hidden inside join or read.
pub(crate) fn evaluate_native(
    projection: &ValidatedTlProjection<'_>,
    package_bytes: &[u8],
    owner: &RequestOwner,
) -> Result<EvaluatedEvidence, CallFailure> {
    evaluate_native_with_prior(projection, None, package_bytes, owner)
}

pub(crate) fn evaluate_native_with_prior(
    projection: &ValidatedTlProjection<'_>,
    prior: Option<&Result<EvaluatedEvidence, CallFailure>>,
    package_bytes: &[u8],
    owner: &RequestOwner,
) -> Result<EvaluatedEvidence, CallFailure> {
    let input = projection.native();
    let bare = BarePackage::new(projection.package()).with_canonical_bytes(package_bytes);
    let package = EvidencePackage::from_package(&bare, &owner.bounds, &owner.workspace)
        .expect("actual native package rows and capture projections");
    if let Some(prior) = prior {
        assert_eq!(
            input.request.ledger.as_ref(),
            Some(
                &prior
                    .as_ref()
                    .expect("successful predecessor call")
                    .result()
                    .ledger
            ),
            "correction fixture must supply the exact predecessor ledger in its request"
        );
    }
    let mut context = owner.eval_context();
    package.evaluate_temporal_evidence(
        &fsl_eval::temporal::evidence::producer_bundle()
            .expect("original evaluator producer selection")
            .admit()
            .expect("real evaluator producer admission"),
        &input.occurrence.node,
        input.request,
        &mut context,
    )
}

/// Both evaluator invocations remain outside the bridge under test.
pub(crate) fn evaluate_tl(
    projection: &ValidatedTlProjection<'_>,
    relation: ResultRelationInput<'_>,
    limits: OwnerLimits,
) -> ValidatedTemporalResult {
    let document = report::evaluate(projection.request(), relation, limits)
        .expect("explicit TL fixture evaluation");
    report::read(document.bytes(), projection.request(), relation, limits)
        .expect("actual TL source result reader")
}

pub(crate) fn map_source(
    source: &ValidatedTemporalResult,
    limits: OwnerLimits,
) -> ValidatedMappedResult {
    let selection = MappingSelection::for_result(source);
    let document = contract_ir::map(source, &selection, limits).expect("actual TL result mapper");
    contract_ir::read(document.bytes(), source, &selection, limits)
        .expect("actual non-evaluating TL mapped-result reader")
}

pub(crate) fn evaluate_mapped(projection: &ValidatedTlProjection<'_>) -> ValidatedMappedResult {
    let limits = projection.selection().owner_limits;
    map_source(
        &evaluate_tl(projection, ResultRelationInput::Original, limits),
        limits,
    )
}
