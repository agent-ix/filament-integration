// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-350: genuine native occurrence, evidence and TL-owner projection.

#[path = "observation_revision/mod.rs"]
mod observation;
use crate::support;

use filament_contract_ir::{
    CheckedNodeId, CheckedNodeKind, CheckedPackageDispatchResult, CheckedPackageEvidence,
    CheckedPackageReadLimits, CheckedPackageV2, ClockConfiguration, ClockExactNumber, TemporalForm,
    read_checked_package,
};
use filament_integration::temporal::{
    NativeProjectionInput, ObservationAdmissionLimits, TlLimits, TlProjectionError,
    TlProjectionSelection, ValidatedTlProjection, project_tl, read_observation_revision,
};
use filament_mltl::observation::authority::{self as a, Limits, OpenClosed, bundle};
use filament_mltl::request::ObservationInputs;
use filament_mltl::tl::wire::OwnerLimits;
use fsl_eval::temporal::{
    ClockCover,
    evidence::{
        CompletenessRecord, EvidencePosition, EvidenceRef, EvidenceRequest, ExecutionDisposition,
        ExecutionOrigin, Payload, Relation, SemanticTriggerIdentity, TemporalEvidenceLimits,
        TraceBinding, TriggerEvidence,
    },
};
use fsl_eval::temporal::{Valuation, evidence::native_atom_operands};
use fsl_foundation::progress::{ProgressClosure, ProgressCompleteness};
use fsl_package::checked_views::{
    Classification, Closure, TemporalSubjectView, mapping_support, temporal_subject,
};
use fsl_semantics::{check::RetainedCheckRefusal, model::accounting::ModelNormalizationLimits};

/// Parse and check original source without bypassing native temporal admission.
pub(crate) fn checked_formula(
    formula: &str,
    profile: &str,
    document: &[u8],
    owner: &support::request_owner::RequestOwner,
) -> Result<fsl_replay::spine::CheckedUnit, Vec<RetainedCheckRefusal>> {
    // A formula marked `@value` ranges over an integer subject, the only subject a
    // window aggregate atom accepts.
    let source = if let Some(body) = formula.strip_prefix("@value ") {
        format!(
            r#"language "ix:native" edition "1-draft";
profile v = "filament.value.complete/v1";
profile t = "{profile}";
temporal Due using t over (e: Int[0, 9]) clock "events" on origin {{
    {body}
}}
"#
        )
    } else {
        format!(
            r#"language "ix:native" edition "1-draft";
profile v = "filament.model.complete/v1";
profile t = "{profile}";
model M = "acme/orders";
temporal Due using t over (g: M::Gadget) clock "model-steps" on origin {{
    {formula}
}}
"#
        )
    };
    let parsed = fsl_replay::spine::parse(
        &fsl_replay::spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "test:temporal-binding"),
            path: "temporal-binding.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("the real source stages admit the temporal unit");
    let packages = fsl_model_intake::package_input([document], &owner.bounds, &owner.workspace)
        .expect("the original domain document reads");
    let models = fsl_replay::spine::select(
        parsed.value(),
        &packages,
        ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("the selected original model admits");
    match fsl_replay::spine::check(
        parsed.value(),
        fsl_replay::spine::UnitCheckOptions::new(
            "agent-ix/temporal-binding".to_owned(),
            models.value(),
            &fsl_replay::spine::DependencyInput::default(),
            fsl_replay::spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    ) {
        Ok(checked) => Ok(checked.into_value()),
        Err(error) => match *error
            .into_refused()
            .expect("a native semantic check refusal")
        {
            fsl_replay::spine::CompileRefusal::Check { refusals } => Err(refusals.into_refusals()),
            other => panic!("original semantic check refusal required: {other:?}"),
        },
    }
}

thread_local! {
    /// The fixed-sample period and unit the next packages on this thread declare.
    static SAMPLE_CLOCK: std::cell::Cell<(&'static str, &'static str)> =
        const { std::cell::Cell::new(("1", "nanoseconds")) };
}

thread_local! {
    /// The status of the completeness view's single fact.
    static COMPLETENESS: std::cell::Cell<a::completeness::FactStatus> =
        const { std::cell::Cell::new(a::completeness::FactStatus::Available) };
}

/// Run `test` with a completeness view whose fact has `status`.
#[allow(dead_code)] // Only the completeness scenarios vary it.
pub(crate) fn with_completeness<T>(
    status: a::completeness::FactStatus,
    test: impl FnOnce() -> T,
) -> T {
    let previous = COMPLETENESS.with(|state| state.replace(status));
    let result = test();
    COMPLETENESS.with(|state| state.set(previous));
    result
}

thread_local! {
    /// Stamps the clock range covers beyond the admitted records.
    static RANGE_EXTRA: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Run `test` with a clock range longer than its admitted records.
#[allow(dead_code)] // Only the missing-sample scenario uses it.
pub(crate) fn with_range_extra<T>(extra: u64, test: impl FnOnce() -> T) -> T {
    let previous = RANGE_EXTRA.with(|range| range.replace(extra));
    let result = test();
    RANGE_EXTRA.with(|range| range.set(previous));
    result
}

thread_local! {
    /// Whether the bundle carries the first observation document twice.
    static DUPLICATE_FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `test` with one observation identity placed in the bundle twice.
#[allow(dead_code)] // Only the duplicate-identity scenario uses it.
pub(crate) fn with_duplicate_first<T>(test: impl FnOnce() -> T) -> T {
    let previous = DUPLICATE_FIRST.with(|flag| flag.replace(true));
    let result = test();
    DUPLICATE_FIRST.with(|flag| flag.set(previous));
    result
}

thread_local! {
    /// First stamp, record count and the record the activation anchors at.
    static POSITIONS: std::cell::Cell<(u64, u64, usize)> = const { std::cell::Cell::new((0, 1, 0)) };
}

/// Run `test` with `count` admitted observation records from stamp `start`, the
/// native instance anchored at record `anchor`.
#[allow(dead_code)] // Only the multi-position scenarios vary the bundle.
pub(crate) fn with_positions<T>(
    start: u64,
    count: u64,
    anchor: usize,
    test: impl FnOnce() -> T,
) -> T {
    let previous = POSITIONS.with(|positions| positions.replace((start, count, anchor)));
    let result = test();
    POSITIONS.with(|positions| positions.set(previous));
    result
}

thread_local! {
    /// Anchors the observation records as samples (`Some(true)`) or event positions
    /// (`Some(false)`) regardless of the declared clock.
    static OBSERVATION_SAMPLE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Run `test` with observation records of the given anchor form.
#[allow(dead_code)] // Only the clock-binding scenarios mix the forms.
pub(crate) fn with_observation_form<T>(sample: bool, test: impl FnOnce() -> T) -> T {
    let previous = OBSERVATION_SAMPLE.with(|form| form.replace(Some(sample)));
    let result = test();
    OBSERVATION_SAMPLE.with(|form| form.set(previous));
    result
}

/// Run `test` with packages declaring a fixed-sample clock of `period` and `unit`.
#[allow(dead_code)] // Only the clock-binding scenarios vary the declared clock.
pub(crate) fn with_sample_clock<T>(
    period: &'static str,
    unit: &'static str,
    test: impl FnOnce() -> T,
) -> T {
    let previous = SAMPLE_CLOCK.with(|clock| clock.replace((period, unit)));
    let result = test();
    SAMPLE_CLOCK.with(|clock| clock.set(previous));
    result
}

/// Emit once and admit twice: the packages have equal contents and distinct owners.
pub(crate) fn packages(
    formula: &str,
    profile: &str,
) -> (CheckedPackageV2, CheckedPackageV2, CheckedNodeId, Vec<u8>) {
    let document =
        std::fs::read(support::fsl_root().join("tests/fixtures/spine-model.semantic-ir.json"))
            .expect("the selected FSL owner fixture exists");
    let owner = support::request_owner::RequestOwner::new();
    let graph =
        checked_formula(formula, profile, &document, &owner).expect("the temporal package checks");
    let record = graph.package().checker_record();
    let selections: Vec<_> = record
        .temporal_clause_facts()
        .iter()
        .filter(|_| !profile.contains("infinite-trace"))
        .map(|facts| {
            fsl_package::UseEmissionBudget::selection(
                graph.source().clone(),
                facts.span(),
                if profile.contains("fixed-sample") {
                    let (period, unit) = SAMPLE_CLOCK.with(std::cell::Cell::get);
                    ClockConfiguration::FixedSample {
                        epoch: ClockExactNumber::Integer {
                            decimal: "0".into(),
                        },
                        // `n/d` declares a rational period.
                        period: match period.split_once('/') {
                            Some((numerator, denominator)) => ClockExactNumber::Rational {
                                numerator: numerator.into(),
                                denominator: denominator.into(),
                            },
                            None => ClockExactNumber::Integer {
                                decimal: period.into(),
                            },
                        },
                        unit: unit.into(),
                    }
                } else if profile.contains("timestamped-event") {
                    ClockConfiguration::TimestampedEvent {
                        timestamp_unit: "nanoseconds".into(),
                    }
                } else {
                    ClockConfiguration::EventPosition {
                        sequence_authority: "events".into(),
                    }
                },
            )
        })
        .collect();
    let emitted =
        fsl_replay::spine::package_with_temporal_selections::<fsl_package::UseEmissionBudget>(
            &graph,
            &selections,
            fsl_replay::spine::PackageEmissionLimits::default()
                .with_output_bytes(fsl_replay::spine::EMIT_OUTPUT_BYTES_DEFAULT),
            &owner.cancel,
        )
        .expect("the producer emits the temporal package");
    let emitted = emitted.into_value();
    assert!(emitted.package().omitted().is_empty());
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
    let admit = || match read_checked_package(bytes, CheckedPackageReadLimits::bounded(), &evidence)
    {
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
    (first, second, clause.clone(), bytes.to_vec())
}

pub(crate) const EVENT: &str = "filament.temporal.event-position.false-extension/v1";
pub(crate) const SAMPLE: &str = "filament.temporal.fixed-sample.false-extension/v1";

#[derive(Clone)]
pub(crate) struct Case<'a> {
    pub(crate) owner: std::rc::Rc<support::request_owner::RequestOwner>,
    pub(crate) package: &'a CheckedPackageV2,
    pub(crate) package_bytes: &'a [u8],
    pub(crate) subject: &'a TemporalSubjectView<'a>,
    pub(crate) classification: &'a Classification,
    pub(crate) surrounding: Closure,
    pub(crate) native: NativeProjectionInput<'a>,
    pub(crate) selection: TlProjectionSelection<'a>,
}
impl<'a> Case<'a> {
    pub(crate) fn project(
        &self,
        limits: TlLimits,
    ) -> Result<ValidatedTlProjection<'a>, TlProjectionError> {
        let context = self.owner.eval_context();
        project_tl(
            self.package,
            self.subject,
            self.classification,
            self.surrounding,
            self.native,
            self.selection,
            limits,
            &context,
        )
    }
}

pub(crate) fn with_case(formula: &str, sample: bool, test: impl FnOnce(Case<'_>)) {
    with_case_scopes(formula, sample, Closure::Complete, OpenClosed::Closed, test);
}

pub(crate) fn with_case_scopes(
    formula: &str,
    sample: bool,
    surrounding: Closure,
    decision: OpenClosed,
    test: impl FnOnce(Case<'_>),
) {
    with_case_watermark(formula, sample, surrounding, decision, 1, test);
}

pub(crate) fn with_case_watermark(
    formula: &str,
    sample: bool,
    surrounding: Closure,
    decision: OpenClosed,
    watermark: u64,
    test: impl FnOnce(Case<'_>),
) {
    let surrounding_state = if surrounding == Closure::Complete {
        OpenClosed::Closed
    } else {
        OpenClosed::Open
    };
    let native_closure = |state| {
        if state == OpenClosed::Closed {
            ProgressClosure::Closed
        } else {
            ProgressClosure::Open
        }
    };
    let profile = if sample { SAMPLE } else { EVENT };
    let (package, _, clause, package_bytes) = packages(formula, profile);
    let owner = std::rc::Rc::new(support::request_owner::RequestOwner::new());
    let subject = temporal_subject(&package, &clause, &owner.bounds, &owner.workspace)
        .expect("checked temporal subject");
    let classification = mapping_support(&subject, surrounding).expect("classification");
    let occurrence = &subject.occurrences()[0];
    let bridge_definition = filament_integration::temporal::read_tl_bridge_definition(
        filament_integration::temporal::TL_BRIDGE_DEFINITION,
        TlLimits::default(),
    )
    .expect("original integration bridge definition");
    let observed_sample = OBSERVATION_SAMPLE
        .with(std::cell::Cell::get)
        .unwrap_or(sample);
    let (start, count, anchor_index) = POSITIONS.with(std::cell::Cell::get);
    let f = observation::Fixture::projection(observation::Shape {
        duplicate_first: DUPLICATE_FIRST.with(std::cell::Cell::get),
        range_extra: RANGE_EXTRA.with(std::cell::Cell::get),
        ..observation::Shape::positions(
            if observed_sample {
                observation::Form::Sample
            } else {
                observation::Form::Event
            },
            start,
            count,
        )
    });
    let watermark = if watermark == 1 {
        start + count + RANGE_EXTRA.with(std::cell::Cell::get)
    } else {
        watermark
    };
    let context = f.context(1, None);
    let owner_limits = Limits::owner_max();
    let selection = f.selection(None);
    let publication =
        bundle::publish(context, &selection, None, owner_limits).expect("owner bundle");
    let observed = f.observation_at(anchor_index);
    let observation = read_observation_revision(
        publication.document().bytes(),
        context,
        &selection,
        &observed,
        None,
        owner_limits,
        ObservationAdmissionLimits::default(),
    )
    .expect("strict integration observation admission");
    let clock_selection =
        a::clock::Selection::new(observation::id("events"), observation::id("clock-version"));
    let clock_document =
        a::clock::derive(context, &clock_selection, owner_limits).expect("clock producer");
    let clock = a::clock::read(
        clock_document.bytes(),
        context,
        &clock_selection,
        owner_limits,
    )
    .expect("clock reader");
    let boundary = || f.boundary_at(watermark);
    let read_progress = |state| {
        let progress_selection = a::progress::Selection::new(
            clock_selection.clone(),
            vec![observation::id("source")],
            boundary(),
            state,
            observation::id("trigger"),
            f.cutoff(),
            observation::id("restoration"),
        );
        let progress_document = a::progress::derive(context, &progress_selection, owner_limits)
            .expect("progress producer");
        let progress = a::progress::read(
            progress_document.bytes(),
            context,
            &progress_selection,
            owner_limits,
        )
        .expect("progress reader");
        progress
    };
    let read_closure = |state| {
        let closure_selection = a::closure::Selection::new(
            observation::id("events"),
            observation::id("clock-version"),
            vec![observation::id("source")],
            boundary(),
            state,
        );
        let closure_document = a::closure::derive(context, &closure_selection, owner_limits)
            .expect("closure producer");
        let closure = a::closure::read(
            closure_document.bytes(),
            context,
            &closure_selection,
            owner_limits,
        )
        .expect("closure reader");
        closure
    };
    let progress = read_progress(decision);
    let closure = read_closure(decision);
    let surrounding_progress = read_progress(surrounding_state);
    let surrounding_closure = read_closure(surrounding_state);
    let completeness_selection = a::completeness::Selection::new(
        observation::id("boundary"),
        boundary(),
        f.qualified
            .records()
            .iter()
            .enumerate()
            .map(|(index, record)| {
                let status = COMPLETENESS.with(std::cell::Cell::get);
                a::completeness::Fact::new(
                    observation::id(&if index == 0 {
                        "member".to_owned()
                    } else {
                        format!("member-{index}")
                    }),
                    // An incomplete fact names no available observation.
                    (status != a::completeness::FactStatus::Incomplete)
                        .then(|| record.identity.clone()),
                    status,
                )
            })
            .collect(),
    );
    let completeness_document =
        a::completeness::derive(context, &completeness_selection, owner_limits)
            .expect("completeness producer");
    let completeness = a::completeness::read(
        completeness_document.bytes(),
        context,
        &completeness_selection,
        owner_limits,
    )
    .expect("completeness reader");
    let availability_selection = a::availability::Selection::new(
        vec![observation::id("result")],
        vec![observation::id("result")],
        a::availability::DependencyState::Available,
        a::availability::DependencyState::Available,
    );
    let availability_document =
        a::availability::derive(context, &availability_selection, owner_limits)
            .expect("availability producer");
    let availability = a::availability::read(
        availability_document.bytes(),
        context,
        &availability_selection,
        owner_limits,
    )
    .expect("availability reader");
    let anchor = observed.payload().observation_identity();
    assert!(
        anchor.parse::<u64>().is_err(),
        "the observation identity is an opaque name, never a numeric anchor"
    );
    let binding = subject.clock_of(occurrence).expect("selected native clock");
    let trigger =
        SemanticTriggerIdentity::new(b"whole-execution:one".as_slice()).expect("origin identity");
    let request = EvidenceRequest {
        trigger: Some(trigger.clone()),
        correspondence: EvidenceRef {
            authority_identity: bridge_definition.authority().to_owned(),
            ..EvidenceRef::named(bridge_definition.identity())
        },
        positions: (0..count)
            .map(|offset| EvidencePosition {
                observation: EvidenceRef {
                    authority_identity: observation.bundle().identity().as_str().to_owned(),
                    authority_revision: observation.bundle().revision().to_string(),
                    ..EvidenceRef::named(
                        f.observation_at(usize::try_from(offset).unwrap())
                            .payload()
                            .observation_identity(),
                    )
                },
                valuations: native_atom_operands(&subject)
                    .iter()
                    .enumerate()
                    .filter_map(|(index, operand)| {
                        operand.as_ref().map(|_| {
                            (
                                u64::try_from(index).unwrap(),
                                if index % 2 == 0 {
                                    Valuation::True
                                } else {
                                    Valuation::False
                                },
                            )
                        })
                    })
                    .collect(),
                position: start + offset,
                ..EvidencePosition::default()
            })
            .collect(),
        anchor: Some(anchor.to_owned()),
        deliveries: Vec::new(),
        origins: vec![ExecutionOrigin {
            identity: trigger,
            payload: Payload::new(b"origin".as_slice()),
            captures: Vec::new(),
        }],
        trigger_evidence: TriggerEvidence::Admitted,
        trigger_scope: ProgressClosure::Closed,
        decision_progress: Some(watermark),
        decision_closure: Some(native_closure(decision)),
        surrounding_progress: Some(watermark),
        surrounding_closure: Some(native_closure(surrounding_state)),
        execution: ExecutionDisposition::Completed,
        completeness: Some(CompletenessRecord {
            reference: EvidenceRef::named("complete"),
            state: ProgressCompleteness::Complete {
                through: start + count - 1,
            },
            facts: Vec::new(),
        }),
        authoritative_origin: Some(true),
        evicted: Vec::new(),
        cover: ClockCover::Exact,
        progress_ledger: None,
        ledger: None,
        relation: Relation::Original,
        control: None,
        binding: TraceBinding {
            profile: subject.profile().definition.identity.clone(),
            clock_name: binding.clock_name.clone(),
            parameters: binding.clock.clone(),
        },
        occurrence: Some(filament_contract_ir::CheckedOccurrence {
            role: occurrence.role.clone(),
            ordinal: occurrence.ordinal,
        }),
        limits: TemporalEvidenceLimits::default(),
    };
    test(Case {
        owner,
        package: &package,
        package_bytes: &package_bytes,
        subject: &subject,
        classification: &classification,
        surrounding,
        native: NativeProjectionInput {
            request: &request,
            occurrence,
        },
        selection: TlProjectionSelection {
            bridge_definition: &bridge_definition,
            observation: &observation,
            clock: &clock,
            observations: ObservationInputs {
                decision_scope_progress: &progress,
                decision_scope_closure: &closure,
                surrounding_execution_progress: &surrounding_progress,
                surrounding_execution_closure: &surrounding_closure,
                completeness: &completeness,
                availability: &availability,
            },
            owner_limits: OwnerLimits::default(),
        },
    });
}
