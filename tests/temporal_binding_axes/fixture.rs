// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original-source packages for capture and shared-declaration correspondence.

use std::collections::BTreeMap;

use filament_contract_ir::{
    CheckedNodeKind, CheckedOccurrence, CheckedPackageDispatchResult, CheckedPackageEvidence,
    CheckedPackageReadLimits, CheckedPackageV2, ClockConfiguration, TemporalForm,
    read_checked_package,
};
use filament_integration::temporal::NativeProjectionInput;
use fsl_eval::temporal::evidence::{CaptureFact, CapturedValue, TraceBinding};
use fsl_eval::temporal::{
    Valuation,
    evidence::{bound_atom_indices, native_atom_operands},
};
use fsl_package::checked_views::instance_bound_atoms;
use fsl_package::checked_views::{ClauseOccurrence, Closure, mapping_support, temporal_subject};
use fsl_semantics::model::accounting::ModelNormalizationLimits;

use crate::{
    projection_support::{self, Case, EVENT},
    support,
};

pub(super) fn declarations(body: &str) -> String {
    format!("temporal Due using t over (g: M::Gadget) clock \"model-steps\" on origin {{ {body} }}")
}

pub(super) fn package(
    declarations: &str,
    owner: &support::request_owner::RequestOwner,
) -> (CheckedPackageV2, Vec<u8>) {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.model.complete/v1\";\n\
         profile t = \"{EVENT}\";\n\
         model M = \"acme/orders\";\n{declarations}\n"
    );
    let model =
        std::fs::read(support::fsl_root().join("tests/fixtures/spine-model.semantic-ir.json"))
            .expect("original model evidence");
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "test:temporal-binding-axes"),
            path: "temporal-binding-axes.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("real temporal source stages");
    let models = fsl_replay::spine::select(
        parsed.value(),
        &fsl_model_intake::package_input([model.as_slice()], &owner.bounds, &owner.workspace)
            .expect("original model input"),
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("real selected model admission");
    let checked = fsl_replay::spine::check(
        parsed.value(),
        fsl_replay::spine::UnitCheckOptions::new(
            "agent-ix/temporal-binding-axes".to_owned(),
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
    let clocks = fsl_replay::spine::request_package_selections(
        &fsl_replay::spine::RequestClocks::new(BTreeMap::from([(
            "model-steps".to_owned(),
            ClockConfiguration::EventPosition {
                sequence_authority: "events".into(),
            },
        )]))
        .expect("the selected event clock is valid"),
        checked.value(),
        &[parsed.value()],
    )
    .expect("the checked model supplies its temporal clock selection");
    let emitted = fsl_package::emit(
        &fsl_package::CheckedPackage::link(graph),
        &fsl_package::EmitRequest::new(fsl_package::EmitLimits::new(
            fsl_replay::spine::EMIT_OUTPUT_BYTES_DEFAULT,
        ))
        .selections(&clocks),
    )
    .expect("actual native emitter");
    assert!(emitted.omitted().is_empty());
    let bytes = emitted.package().bytes();
    let wire: serde_json::Value = serde_json::from_slice(bytes).expect("emitted package JSON");
    let mut evidence = CheckedPackageEvidence::new();
    for feature in wire["lock"]["required_features"]
        .as_array()
        .expect("required features")
    {
        evidence.support_feature(feature.as_str().expect("feature identity"));
    }
    evidence
        .insert_domain_package_document("acme/orders", model.as_slice())
        .expect("reader model evidence");
    match read_checked_package(bytes, CheckedPackageReadLimits::bounded(), &evidence) {
        CheckedPackageDispatchResult::AdmittedV2(package) => (*package, bytes.to_vec()),
        other => panic!("strict IR admission: {other:?}"),
    }
}

pub(super) fn with_source(
    declarations: &str,
    selected_name: &str,
    captures: &[&[u8]],
    test: impl FnOnce(Case<'_>),
) {
    projection_support::with_case("holds(true)", false, |base| {
        let (package, package_bytes) = package(declarations, &base.owner);
        let mut selected: Option<ClauseOccurrence> = None;
        for (node, kind) in package
            .resolved_graph()
            .nodes
            .iter()
            .zip(package.node_kinds())
        {
            if *kind != CheckedNodeKind::Temporal(TemporalForm::TemporalClause) {
                continue;
            }
            let subject = temporal_subject(
                &package,
                &node.node_id,
                &base.owner.bounds,
                &base.owner.workspace,
            )
            .expect("actual temporal view")
            .expect("checked temporal view");
            for occurrence in subject.occurrences() {
                if subject.name_of(occurrence) == Some(selected_name) {
                    assert!(
                        selected.replace(occurrence.clone()).is_none(),
                        "one selected authored occurrence"
                    );
                }
            }
        }
        let occurrence = selected.expect("authored occurrence exists");
        let subject = temporal_subject(
            &package,
            &occurrence.node,
            &base.owner.bounds,
            &base.owner.workspace,
        )
        .expect("selected view")
        .expect("checked temporal view");
        let classification = mapping_support(&subject, Closure::Complete).expect("classification");
        let mut request = base.native.request.clone();
        request.occurrence = Some(CheckedOccurrence {
            role: occurrence.role.clone(),
            ordinal: occurrence.ordinal,
        });
        let clock = subject
            .clock_of(&occurrence)
            .expect("actual selected clock row");
        request.binding = TraceBinding {
            profile: subject.profile().definition.identity.clone(),
            clock_name: clock.clock_name.clone(),
            parameters: clock.clock.clone(),
        };
        request.origins[0].captures = captures
            .iter()
            .map(|value| CaptureFact::Value {
                anchor: base.native.request.anchor.as_deref().unwrap().into(),
                value: CapturedValue::new(value.to_vec()),
            })
            .collect();
        let atoms = native_atom_operands(&subject);
        let bound_atoms = instance_bound_atoms(&subject, &base.owner.bounds, &base.owner.workspace)
            .expect("instance-bound atom extraction stops only under owner limits")
            .expect("actual instance-bound atoms admitted");
        let bound = bound_atom_indices(subject.formula_graph(), &bound_atoms).unwrap();
        request.positions[0].valuations.clear();
        request.positions[0].instance_valuations.clear();
        for (index, operand) in atoms.iter().enumerate() {
            if operand.is_none() {
                continue;
            }
            let atom = u64::try_from(index).unwrap();
            if bound.contains(&atom) {
                request.positions[0]
                    .instance_valuations
                    .entry(request.trigger.clone().unwrap())
                    .or_default()
                    .insert(atom, Valuation::True);
            } else {
                request.positions[0]
                    .valuations
                    .insert(atom, Valuation::True);
            }
        }
        test(Case {
            owner: base.owner.clone(),
            package: &package,
            package_bytes: &package_bytes,
            subject: &subject,
            classification: &classification,
            surrounding: Closure::Complete,
            native: NativeProjectionInput {
                request: &request,
                occurrence: &occurrence,
            },
            selection: base.selection,
        });
    });
}
