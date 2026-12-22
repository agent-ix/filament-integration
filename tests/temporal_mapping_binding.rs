// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-350 input binding through the public FSL producer and strict IR reader.

mod support;

use filament_contract_ir::{
    CheckedNodeId, CheckedNodeKind, CheckedPackageDispatchResult, CheckedPackageEvidence,
    CheckedPackageReadLimits, CheckedPackageV2, TemporalForm, read_checked_package_bounded,
};
use filament_integration::temporal::{MappingBindingRefusal, validate_mapping_binding};
use fsl_package::checked_views::{Closure, Support, Target, mapping_support, temporal_subject};
use fsl_semantics::model::accounting::ModelNormalizationLimits;
use ix_trace_rs::trace;

/// Emit once and admit twice: the packages have equal contents and distinct owners.
fn packages() -> (CheckedPackageV2, CheckedPackageV2, CheckedNodeId) {
    let owner = support::request_owner::RequestOwner::new();
    let document =
        std::fs::read(support::fsl_root().join("tests/fixtures/spine-model.semantic-ir.json"))
            .expect("the selected FSL owner fixture exists");
    let source = r#"language "ix:native" edition "1-draft";
profile v = "filament.model.complete/v1";
profile t = "filament.temporal.event-position.false-extension/v1";
model M = "acme/orders";
temporal Due using t over (g: M::Gadget) clock "model-steps" on origin {
    eventually[0,2] holds(true)
}
"#;
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "test:temporal-binding"),
            path: "temporal-binding.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("real temporal source stages");
    let models = fsl_replay::spine::select(
        parsed.value(),
        &fsl_model_intake::package_input([document.as_slice()], &owner.bounds, &owner.workspace)
            .expect("original model input"),
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("real selected model admission");
    let checked = fsl_replay::spine::check(
        parsed.value(),
        fsl_replay::spine::UnitCheckOptions::new(
            "agent-ix/temporal-binding".to_owned(),
            models.value(),
            &fsl_replay::spine::DependencyInput::default(),
            fsl_replay::spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .expect("real semantic checking");
    let graph = checked
        .value()
        .package()
        .checker_record()
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("checker graph copies under request owner");
    let selections = fsl_replay::spine::request_package_selections(
        &fsl_replay::spine::RequestClocks::default(),
        checked.value(),
        &[parsed.value()],
    )
    .expect("the checked model supplies its temporal clock selection");
    let emitted = fsl_package::emit(
        &fsl_package::CheckedPackage::link(graph),
        &fsl_package::EmitRequest::new(fsl_package::EmitLimits::new(
            fsl_replay::spine::EMIT_OUTPUT_BYTES_DEFAULT,
        ))
        .selections(&selections),
    )
    .expect("the producer emits the temporal package");
    assert!(emitted.omitted().is_empty());
    let bytes = emitted.package().bytes();
    let wire: serde_json::Value = serde_json::from_slice(bytes).expect("emitted JSON");
    let mut evidence = CheckedPackageEvidence::new();
    for feature in wire["lock"]["required_features"]
        .as_array()
        .expect("required features")
    {
        evidence.support_feature(feature.as_str().expect("feature identity"));
    }
    evidence
        .insert_domain_package_document("acme/orders", document.as_slice())
        .expect("the original model document is reader evidence");
    let admit = || match read_checked_package_bounded(
        bytes,
        CheckedPackageReadLimits::bounded(),
        &evidence,
        &owner.bounds,
        &owner.workspace,
    ) {
        CheckedPackageDispatchResult::AdmittedV2(package) => *package,
        other => panic!("the strict reader admits the producer output: {other:?}"),
    };
    let first = admit();
    let second = admit();
    let clauses: Vec<_> = first
        .resolved_graph()
        .nodes
        .iter()
        .zip(first.node_kinds())
        .filter(|(_, kind)| **kind == CheckedNodeKind::Temporal(TemporalForm::TemporalClause))
        .map(|(node, _)| node.node_id.clone())
        .collect();
    let [clause] = clauses.as_slice() else {
        panic!("exactly one temporal clause");
    };
    (first, second, clause.clone())
}

/// This is the instance-binding precondition, not whole FR-350 projection evidence.
#[trace("IT-022-SC-01", "FR-350-AC-2")]
#[test]
fn equal_admissions_do_not_authorize_a_foreign_subject_instance() {
    let (first, second, clause) = packages();
    let owner = support::request_owner::RequestOwner::new();
    let subject = temporal_subject(&first, &clause, &owner.bounds, &owner.workspace)
        .expect("first subject bounded walk")
        .expect("first subject reads");
    let other = temporal_subject(&second, &clause, &owner.bounds, &owner.workspace)
        .expect("second subject bounded walk")
        .expect("second subject reads");
    let classification = mapping_support(&subject, Closure::Complete).expect("classification");
    let other_classification = mapping_support(&other, Closure::Complete).expect("classification");
    assert_eq!(classification.support, other_classification.support);
    assert_eq!(classification.retained, other_classification.retained);
    assert_eq!(
        classification.selection().package(),
        other_classification.selection().package()
    );
    assert_eq!(
        classification.selection().definition_artifact(),
        other_classification.selection().definition_artifact()
    );
    assert_ne!(
        classification.selection().admission_binding(),
        other_classification.selection().admission_binding()
    );
    assert!(subject.belongs_to(&first));
    assert!(!subject.belongs_to(&second));
    assert_eq!(
        validate_mapping_binding(&first, &subject, &classification, Closure::Complete),
        Ok(())
    );
    assert_eq!(
        validate_mapping_binding(&second, &subject, &classification, Closure::Complete),
        Err(MappingBindingRefusal::ForeignSubject)
    );
    assert_eq!(
        validate_mapping_binding(&first, &subject, &other_classification, Closure::Complete),
        Err(MappingBindingRefusal::ForeignClassification)
    );
    assert_eq!(
        validate_mapping_binding(&first, &other, &classification, Closure::Complete),
        Err(MappingBindingRefusal::ForeignSubject)
    );
    assert_eq!(
        validate_mapping_binding(&second, &other, &other_classification, Closure::Complete),
        Ok(())
    );

    let mut altered = classification.clone();
    altered.support = Support::Unsupported { dimensions: vec![] };
    assert_eq!(
        validate_mapping_binding(&first, &subject, &altered, Closure::Complete),
        Err(MappingBindingRefusal::ClassificationMismatch)
    );
    let mut altered = classification.clone();
    altered.retained.profile.definition.authority = "foreign".into();
    assert_eq!(
        validate_mapping_binding(&first, &subject, &altered, Closure::Complete),
        Err(MappingBindingRefusal::ClassificationMismatch)
    );
    assert_eq!(
        validate_mapping_binding(&first, &subject, &classification, Closure::Open),
        Err(MappingBindingRefusal::ClassificationMismatch)
    );
    assert!(matches!(
        classification.support,
        Support::Supported {
            target: Target::ClosedTrace,
            ..
        }
    ));
    let cloned = first.clone();
    let clone_subject = temporal_subject(&cloned, &clause, &owner.bounds, &owner.workspace)
        .expect("clone subject bounded walk")
        .expect("clone subject");
    assert_eq!(
        validate_mapping_binding(&cloned, &clone_subject, &classification, Closure::Complete),
        Ok(())
    );
    let moved = cloned;
    let moved_subject = temporal_subject(&moved, &clause, &owner.bounds, &owner.workspace)
        .expect("moved subject bounded walk")
        .expect("moved subject");
    assert_eq!(
        validate_mapping_binding(&moved, &moved_subject, &classification, Closure::Complete),
        Ok(())
    );
}
