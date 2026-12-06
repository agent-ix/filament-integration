// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Original refund evidence admitted independently of the transport receipt.

use filament_observation as obs;
use ix_trace_rs::implements;
use obs::authority::{self, bundle, query, AuthoritySelection, Context, History, SubjectSelection};
use obs::{
    AdmissionOutcome, AdmissionRequest, AdmittedRecord, Anchor, ClockRange, Digest, Identity,
    Member, ObservationBinding, PackageSelection, QualifiedObservation, QualifiedSubject,
    Relationship, RelationshipExtent, RelationshipExtentState, RelationshipIdentity,
    ResourceLimits, ScopeKind, ScopeSelection, StaticProducerBundle, SubjectIdentity, SubjectKind,
    ValueState, Visibility,
};
use serde::Deserialize;

/// Native observation failures retain the original owner's typed conditions.
#[derive(Debug, thiserror::Error)]
pub enum QObsFault {
    /// The raw selected producer proposal failed its real admission boundary.
    #[error("QObs producer: {0}")]
    Producer(#[from] obs::Refusal),
    /// The authority-qualified subject/relationship constructor refused.
    #[error("QObs reference: {0:?}")]
    Reference(obs::ReferenceRefusal),
    /// Actual admission failed; retain incomplete and refused distinctly.
    #[error("QObs admission: {0:?}")]
    Admission(Box<AdmissionOutcome>),
    /// Actual owner derivation/read/query error, with its measured partial usage.
    #[error("QObs authority: {0}")]
    Authority(#[from] authority::Error),
    /// The admitted original fixture lacks its required record.
    #[error("QObs original refund record missing")]
    MissingRecord,
    /// The explicit independently supplied constructor-facts input is malformed.
    #[error("QObs original constructor facts invalid")]
    InvalidOriginalFacts,
}

/// Explicit independently supplied inputs for the original refund constructor.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginalConstructorFacts {
    package: PackageFacts,
    order: SubjectFacts,
    shipment: SubjectFacts,
    relationship: RelationshipFacts,
    record: RecordFacts,
    scope: ScopeFacts,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageFacts {
    format: String,
    identity: String,
    revision: String,
    digest_bytes: Vec<u8>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubjectFacts {
    kind: String,
    identity: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RelationshipFacts {
    identity: String,
    declaration: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordFacts {
    identity: String,
    binding_identity: String,
    source_identity: String,
    schema_identity: String,
    signal_identity: String,
    trigger_identity: String,
    unit: String,
    value_type: String,
    canonical_value: String,
    anchor_nanos: i64,
    event_time_nanos: i64,
    ingestion_time_nanos: i64,
    clock_identity: String,
    clock_revision: String,
    clock_uncertainty_nanos: u64,
    visibility: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopeFacts {
    population_identity: String,
    membership_rule_identity: String,
    membership_digest_bytes: Vec<u8>,
    member_identity: String,
    observation_source: String,
    completeness_dependency: String,
    progress_dependency: String,
    clock_identity: String,
    clock_revision: String,
    closure_identity: String,
    closure_digest_bytes: Vec<u8>,
    window_identity: String,
    range_start_nanos: i64,
    range_end_nanos: i64,
    membership_complete: bool,
}

impl From<obs::ReferenceRefusal> for QObsFault {
    fn from(error: obs::ReferenceRefusal) -> Self {
        Self::Reference(error)
    }
}

/// Retained complete native business evidence, distinct from request and receipt.
///
/// `qualify_refund` uses one real `Context` (the owner's Copy borrowed view) for
/// all owner derivations and strict reads. Its pointees are the original boxed
/// qualified history and boxed authority/subject selections retained here. Each
/// owner returns an owned validated capability, not a borrow of that stack cell.
/// Moving these boxes into the invocation preserves their original pointees;
/// sharing the invocation through `Arc` retains them, every document/selection,
/// the owned views, lineage and original Evaluation through final settlement.
/// No stack Context is stored here, and no context is decoded from artifact JSON.
pub struct RefundEvidence {
    /// Original constructor-private admitted history, never rebuilt from output.
    pub qualified: Box<QualifiedObservation>,
    /// Independent authority selection used by all derivation and strict reads.
    pub authority: Box<AuthoritySelection>,
    /// Independent subject selection used by all derivation and strict reads.
    pub subject: Box<SubjectSelection>,
    /// Every required complete-v1 owner document, in stable role order.
    pub documents: Vec<(bundle::ComponentRole, authority::Document)>,
    /// Actual strict-read observation capability.
    pub observation: authority::observation::View,
    /// All original strict-read record capabilities, including multi-record controls.
    pub observations: Vec<authority::observation::View>,
    /// Actual strict-read population capability.
    pub population: authority::population::View,
    /// Actual strict-read position capability.
    pub position: authority::position::View,
    /// Actual strict-read clock capability.
    pub clock: authority::clock::View,
    /// Actual strict-read partial-value capability.
    pub partial: authority::partial::View,
    /// Actual strict-read capture capability.
    pub capture: authority::capture::View,
    /// Actual strict-read progress capability.
    pub progress: authority::progress::View,
    /// Actual strict-read closure capability.
    pub closure: authority::closure::View,
    /// Actual strict-read completeness capability.
    pub completeness: authority::completeness::View,
    /// Actual strict-read activation capability using the actual proofs above.
    pub activation: authority::activation::View,
    /// Actual strict-read availability capability.
    pub availability: authority::availability::View,
    /// Real complete-v1 publication and its original selected components.
    pub publication: bundle::Publication,
    /// Strict-read complete bundle, with every embedded native payload.
    pub bundle: bundle::View,
    /// Strict-read native lineage; retained through Runtime settlement.
    pub lineage: bundle::LineageView,
    /// Original typed complete/incomplete/refused query evaluation.
    pub evaluation: query::Evaluation,
    /// Original native authority resource ceilings.
    pub limits: authority::Limits,
    /// Original native query resource ceilings.
    pub query_limits: query::Limits,
    /// Original independently authored selections retained with their owner views.
    pub selections: RefundSelections,
}

/// Actual native selections used for derivation, strict read and query.
/// None is recovered from bytes under test.
pub struct RefundSelections {
    /// Original record and cutoff selection.
    pub observation: authority::observation::Selection,
    /// Every independent record/cutoff selection in population order.
    pub observations: Vec<authority::observation::Selection>,
    /// Original position selection.
    pub position: authority::position::Selection,
    /// Original clock selection.
    pub clock: authority::clock::Selection,
    /// Original partial-value selection.
    pub partial: authority::partial::Selection,
    /// Original capture selection.
    pub capture: authority::capture::Selection,
    /// Original progress selection.
    pub progress: authority::progress::Selection,
    /// Original closure selection.
    pub closure: authority::closure::Selection,
    /// Original completeness selection.
    pub completeness: authority::completeness::Selection,
    /// Original activation selection, including real native proof capabilities.
    pub activation: authority::activation::Selection,
    /// Original availability selection.
    pub availability: authority::availability::Selection,
    /// Complete-v1 selected native components.
    pub bundle: bundle::Selection,
    /// Complete query axes and plan.
    pub query: query::Selection,
}

impl serde::Serialize for RefundEvidence {
    #[implements("FSL-FR-1061-AC-4", "FSL-FR-1061-AC-5")]
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("RefundEvidence", 24)?;
        // Exact owner documents carry their full envelope, identity, authority,
        // subject and native payload. Usage is retained alongside every document.
        let documents: Vec<_> = self
            .documents
            .iter()
            .map(|(role, document)| (*role, document.bytes(), document.usage()))
            .collect();
        state.serialize_field("documents", &documents)?;
        state.serialize_field("observation", self.observation.payload())?;
        state.serialize_field(
            "observations",
            &self
                .observations
                .iter()
                .map(|view| view.payload())
                .collect::<Vec<_>>(),
        )?;
        state.serialize_field("population", self.population.payload())?;
        state.serialize_field("position", self.position.payload())?;
        state.serialize_field("clock", self.clock.payload())?;
        state.serialize_field("partial", self.partial.payload())?;
        state.serialize_field("capture", self.capture.payload())?;
        state.serialize_field("progress", self.progress.payload())?;
        state.serialize_field("closure", self.closure.payload())?;
        state.serialize_field("completeness", self.completeness.payload())?;
        state.serialize_field("activation", self.activation.payload())?;
        state.serialize_field("availability", self.availability.payload())?;
        state.serialize_field("bundle", self.bundle.bytes())?;
        state.serialize_field("bundle_usage", &self.publication.document().usage())?;
        state.serialize_field("lineage", self.lineage.document().bytes())?;
        state.serialize_field("lineage_usage", &self.lineage.document().usage())?;
        state.serialize_field("query", self.evaluation.bytes())?;
        state.serialize_field("query_usage", &QueryUsage(self.evaluation.usage()))?;
        state.serialize_field(
            "admission_limits",
            &AdmissionLimits(self.qualified.limits()),
        )?;
        state.serialize_field("limits", &AuthorityLimits(self.limits))?;
        state.serialize_field(
            "effective_limits",
            &AuthorityLimits(self.limits.effective()),
        )?;
        state.serialize_field("query_limits", &QueryLimits(self.query_limits))?;
        state.serialize_field(
            "effective_query_limits",
            &QueryLimits(self.query_limits.effective()),
        )?;
        state.end()
    }
}

struct AuthorityLimits(authority::Limits);
struct QueryLimits(query::Limits);
struct QueryUsage(query::Usage);
struct AdmissionLimits(obs::ResourceLimits);

macro_rules! serialize_native_fields {
    ($wrapper:ident, $name:literal, $count:expr, $($field:ident),+ $(,)?) => {
        impl serde::Serialize for $wrapper {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let mut state = serializer.serialize_struct($name, $count)?;
                $(state.serialize_field(stringify!($field), &self.0.$field)?;)+
                state.end()
            }
        }
    };
}

serialize_native_fields!(
    AuthorityLimits,
    "Limits",
    13,
    max_input_bytes,
    max_output_bytes,
    max_depth,
    max_string_bytes,
    max_population_entries,
    max_positions,
    max_capture_bindings,
    max_required_sources,
    max_bundle_components,
    max_replacements,
    max_conflicts,
    max_lineage_children,
    max_visited_fields
);
serialize_native_fields!(
    QueryLimits,
    "Limits",
    6,
    max_input_bytes,
    max_members,
    max_arithmetic_steps,
    max_work,
    max_state_bytes,
    max_output_bytes
);
serialize_native_fields!(
    QueryUsage,
    "Usage",
    7,
    input_bytes,
    members,
    occurrences,
    arithmetic_steps,
    work,
    state_bytes,
    output_bytes
);
serialize_native_fields!(
    AdmissionLimits,
    "ResourceLimits",
    4,
    max_records,
    max_members,
    max_relationships,
    max_required_relationships
);

fn id(text: &str) -> Identity {
    Identity::new(text)
}

/// Independent closure controls; these introduce no additional original refund facts.
#[derive(Clone, Copy, Debug)]
pub enum QueryControl {
    /// Closed first window [0,30), with boundary records at 0 and 29.
    FirstWindow,
    /// Closed adjacent window [30,60), with its distinct boundary record at 30.
    SecondWindow,
    /// Closed explicit snapshot with exposure order S2 then S1, times 100/-100.
    ClosedSnapshot,
}

#[derive(Clone, Copy)]
enum EvidenceProfile {
    OriginalRefund,
    Control(QueryControl),
}

impl EvidenceProfile {
    fn range(self) -> (i128, i128) {
        match self {
            Self::Control(QueryControl::SecondWindow) => (30, 60),
            _ => (0, 30),
        }
    }
    fn capture_id(self, index: usize) -> Identity {
        match self {
            Self::OriginalRefund => id("capture:refund-amount"),
            Self::Control(_) => id(&format!("capture:refund:{index}")),
        }
    }
    fn exposure_order(self, length: usize) -> Vec<usize> {
        match self {
            Self::Control(QueryControl::ClosedSnapshot) => (0..length).rev().collect(),
            _ => (0..length).collect(),
        }
    }
    fn ledger(self) -> Identity {
        match self {
            Self::OriginalRefund => id("ledger:O1"),
            Self::Control(_) => id("ledger:query"),
        }
    }
    #[implements("FSL-FR-1061-AC-4", "FSpec-FR-182-AC-5")]
    fn result(self) -> Identity {
        match self {
            Self::OriginalRefund => id("result:R1"),
            Self::Control(_) => id("result:query"),
        }
    }
}

/// Qualify an independent real population for adjacent-window/snapshot controls.
/// Each call separately admits and seals its own records, membership and context.
#[implements("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
pub fn qualify_query_control(
    producer_bytes: &[u8],
    facts: OriginalConstructorFacts,
    control: QueryControl,
    limits: authority::Limits,
    query_limits: query::Limits,
) -> Result<RefundEvidence, QObsFault> {
    let mut request = refund_request(producer_bytes, facts, limits)?;
    let original = request
        .records
        .first()
        .ok_or(QObsFault::MissingRecord)?
        .clone();
    let effects: &[(&str, &str, i128)] = match control {
        QueryControl::FirstWindow => &[("shipment:start", "1", 0), ("shipment:last", "1", 29)],
        QueryControl::SecondWindow => &[("shipment:boundary", "1", 30)],
        QueryControl::ClosedSnapshot => &[("shipment:S1", "4", -100), ("shipment:S2", "6", 100)],
    };
    request.records.clear();
    request.relationships.clear();
    request.scope.members.clear();
    request.scope.required_member_identities.clear();
    for (index, (effect_identity, value, event)) in effects.iter().enumerate() {
        let relationship_id = RelationshipIdentity::new(format!("relationship:refund:{index}"))?;
        let effect = QualifiedSubject::new(
            &request.producer,
            SubjectKind::new("ix://agent-ix/commerce/type/Shipment")?,
            SubjectIdentity::new(*effect_identity)?,
        );
        request.relationships.push(Relationship::new(
            &request.producer,
            "ix://agent-ix/commerce/relationship/Order-shipment",
            relationship_id.clone(),
            request.expected_subject.clone(),
            effect,
        )?);
        let anchor = match control {
            QueryControl::SecondWindow => *event,
            _ => 10,
        };
        let mut record = AdmittedRecord {
            value: ValueState::Present {
                value_type: id("signed-integer"),
                canonical_value: (*value).to_owned(),
            },
            anchor: Anchor::TimestampNanos(anchor),
            event_time_nanos: *event,
            ingestion_time_nanos: Some(event + 1),
            clock_uncertainty_nanos: 0,
            causal_relationship_identity: Some(relationship_id),
            ..original.clone()
        };
        record.identity = authority::observation::record_identity(&record, limits)?;
        let member_identity = id(&format!("member:refund:{index}"));
        request
            .scope
            .required_member_identities
            .push(member_identity.clone());
        request.scope.members.push(Member {
            object_identity: member_identity,
            record_identity: record.identity.clone(),
            anchor: Anchor::TimestampNanos(anchor),
        });
        request.records.push(record);
    }
    request.scope.kind = match control {
        QueryControl::FirstWindow => ScopeKind::Window {
            window_identity: id("window:O1"),
        },
        QueryControl::SecondWindow => ScopeKind::Window {
            window_identity: id("window:O1-next"),
        },
        QueryControl::ClosedSnapshot => ScopeKind::Snapshot {
            snapshot_identity: id("snapshot:O1"),
        },
    };
    let profile = EvidenceProfile::Control(control);
    let (start_nanos, end_nanos) = profile.range();
    request.scope.range = ClockRange::Timestamp {
        start_nanos,
        end_nanos,
    };
    request.scope.completeness_dependencies = vec![id("completeness:refunds")];
    request.scope.progress_dependencies = vec![id("progress:refunds")];
    request.limits = ResourceLimits {
        max_records: effects.len(),
        max_members: effects.len(),
        max_relationships: effects.len(),
        max_required_relationships: 0,
    };
    authority::population::assign_request_identities(&mut request, limits)?;
    let qualified = admit_request(request)?;
    qualify_population(qualified, profile, limits, query_limits)
}

/// Construct the original independently supplied refund facts through public APIs.
/// The input is the raw listed producer proposal, never a trusted context export.
///
/// Fixture contract (FSpec-FR-182-AC-5): the packet supplies these original business
/// facts through its listed `original-constructor-facts.json` input. All five independent
/// expected observations carry this same 24-field business value. The attempt request
/// amount is separate and does not alter the supplied observation value.
#[implements("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
pub fn admit_refund(
    producer_bytes: &[u8],
    facts: OriginalConstructorFacts,
    limits: authority::Limits,
) -> Result<Box<QualifiedObservation>, QObsFault> {
    let mut request = refund_request(producer_bytes, facts, limits)?;
    authority::population::assign_request_identities(&mut request, limits)?;
    admit_request(request)
}

fn admit_request(request: AdmissionRequest) -> Result<Box<QualifiedObservation>, QObsFault> {
    match obs::admit(request) {
        AdmissionOutcome::Available { observation } => Ok(observation),
        outcome => Err(QObsFault::Admission(Box::new(outcome))),
    }
}

#[implements("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
fn refund_request(
    producer_bytes: &[u8],
    facts: OriginalConstructorFacts,
    limits: authority::Limits,
) -> Result<AdmissionRequest, QObsFault> {
    if facts.record.visibility != "external" || !facts.scope.membership_complete {
        return Err(QObsFault::InvalidOriginalFacts);
    }
    let digest = |bytes: Vec<u8>| -> Result<Digest, QObsFault> {
        let value: [u8; 32] = bytes
            .try_into()
            .map_err(|_| QObsFault::InvalidOriginalFacts)?;
        Ok(Digest::new(value))
    };
    let producer = StaticProducerBundle::admit_json(producer_bytes)?;
    let order = QualifiedSubject::new(
        &producer,
        SubjectKind::new(facts.order.kind.as_str())?,
        SubjectIdentity::new(facts.order.identity.as_str())?,
    );
    let shipment = QualifiedSubject::new(
        &producer,
        SubjectKind::new(facts.shipment.kind.as_str())?,
        SubjectIdentity::new(facts.shipment.identity.as_str())?,
    );
    let relationship_id = RelationshipIdentity::new(facts.relationship.identity.as_str())?;
    let declaration = &facts.relationship.declaration;
    let relationship = Relationship::new(
        &producer,
        declaration,
        relationship_id.clone(),
        order.clone(),
        shipment,
    )?;
    let extent =
        RelationshipExtent::new(&producer, declaration, RelationshipExtentState::Complete)?;
    let record = AdmittedRecord {
        identity: id(&facts.record.identity),
        binding_identity: id(&facts.record.binding_identity),
        source_identity: id(&facts.record.source_identity),
        schema_identity: id(&facts.record.schema_identity),
        subject: order.clone(),
        signal_identity: id(&facts.record.signal_identity),
        trigger_identity: id(&facts.record.trigger_identity),
        unit: id(&facts.record.unit),
        value: ValueState::Present {
            value_type: id(&facts.record.value_type),
            canonical_value: facts.record.canonical_value.clone(),
        },
        visibility: Visibility::External,
        anchor: Anchor::TimestampNanos(i128::from(facts.record.anchor_nanos)),
        event_time_nanos: i128::from(facts.record.event_time_nanos),
        ingestion_time_nanos: Some(i128::from(facts.record.ingestion_time_nanos)),
        causal_relationship_identity: Some(relationship_id),
        clock_identity: id(&facts.record.clock_identity),
        clock_revision: id(&facts.record.clock_revision),
        clock_uncertainty_nanos: facts.record.clock_uncertainty_nanos,
    };
    let record_identity = authority::observation::record_identity(&record, limits)?;
    let request = AdmissionRequest {
        package: PackageSelection {
            format: facts.package.format,
            identity: id(&facts.package.identity),
            revision: id(&facts.package.revision),
            digest: digest(facts.package.digest_bytes)?,
        },
        producer,
        binding: ObservationBinding {
            identity: id(&facts.record.binding_identity),
            source_identity: id(&facts.record.source_identity),
            schema_identity: id(&facts.record.schema_identity),
            signal_identity: id(&facts.record.signal_identity),
            trigger_identity: id(&facts.record.trigger_identity),
            unit: id(&facts.record.unit),
            subject_kind: order.kind().clone(),
            required: true,
        },
        expected_subject: order,
        relationships: vec![relationship],
        relationship_extents: vec![extent],
        required_relationships: Vec::new(),
        scope: ScopeSelection {
            population_identity: id(&facts.scope.population_identity),
            membership_rule_identity: id(&facts.scope.membership_rule_identity),
            membership_digest: digest(facts.scope.membership_digest_bytes)?,
            membership_document: Vec::new(),
            required_member_identities: vec![id(&facts.scope.member_identity)],
            observation_sources: vec![id(&facts.scope.observation_source)],
            completeness_dependencies: vec![id(&facts.scope.completeness_dependency)],
            progress_dependencies: vec![id(&facts.scope.progress_dependency)],
            clock_identity: id(&facts.scope.clock_identity),
            clock_revision: id(&facts.scope.clock_revision),
            membership_complete: facts.scope.membership_complete,
            closure_identity: Some(id(&facts.scope.closure_identity)),
            closure_digest: Some(digest(facts.scope.closure_digest_bytes)?),
            kind: ScopeKind::Window {
                window_identity: id(&facts.scope.window_identity),
            },
            range: ClockRange::Timestamp {
                start_nanos: i128::from(facts.scope.range_start_nanos),
                end_nanos: i128::from(facts.scope.range_end_nanos),
            },
            members: vec![Member {
                object_identity: id(&facts.scope.member_identity),
                record_identity: record_identity.clone(),
                anchor: Anchor::TimestampNanos(i128::from(facts.record.anchor_nanos)),
            }],
        },
        records: vec![AdmittedRecord {
            identity: record_identity,
            ..record
        }],
        limits: ResourceLimits {
            max_records: 1,
            max_members: 1,
            max_relationships: 1,
            max_required_relationships: 0,
        },
    };
    Ok(request)
}

/// Derive, strictly read and retain every complete-v1 refund authority component.
#[implements("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
pub fn qualify_refund(
    producer_bytes: &[u8],
    facts: OriginalConstructorFacts,
    limits: authority::Limits,
    query_limits: query::Limits,
) -> Result<RefundEvidence, QObsFault> {
    let qualified = admit_refund(producer_bytes, facts, limits)?;
    qualify_population(
        qualified,
        EvidenceProfile::OriginalRefund,
        limits,
        query_limits,
    )
}

#[implements("FSpec-FR-182-AC-5", "FSpec-IT-078-SC-02")]
fn qualify_population(
    qualified: Box<QualifiedObservation>,
    profile: EvidenceProfile,
    limits: authority::Limits,
    query_limits: query::Limits,
) -> Result<RefundEvidence, QObsFault> {
    let (start, end) = profile.range();
    let scope_identity = match &qualified.scope().kind {
        ScopeKind::Window { window_identity } => window_identity.clone(),
        ScopeKind::Snapshot { snapshot_identity } => snapshot_identity.clone(),
    };
    let authority = Box::new(AuthoritySelection {
        definition_identity: id("definition:qobs-owner"),
        definition_revision: id("1"),
        definition_digest: Digest::new([9; 32]),
    });
    let subject = Box::new(SubjectSelection {
        scope_identity,
        population_identity: qualified.scope().population_identity.clone(),
    });
    let context = Context::new(History::batch(&qualified), &authority, &subject, 1, None);
    let record = qualified
        .records()
        .first()
        .ok_or(QObsFault::MissingRecord)?;
    let boundary = authority::TemporalBoundary::TimestampedEvent {
        lower_nanos: start,
        upper_inclusive_nanos: end - 1,
        carrier_end_exclusive_nanos: end,
        watermark_nanos: end,
    };
    let cutoff = || {
        authority::observation::CutoffSelection::new(
            id("clock:event-time"),
            id("1"),
            end + 10,
            authority::observation::CutoffRule::IngestionTimeAtOrBefore,
            id("1"),
        )
    };
    let mut documents = Vec::new();
    macro_rules! component {
        ($module:ident, $role:ident, $selection:expr) => {{
            let selection = $selection;
            let document = authority::$module::derive(context, &selection, limits)?;
            let view = authority::$module::read(document.bytes(), context, &selection, limits)?;
            documents.push((bundle::ComponentRole::$role, document));
            (view, selection)
        }};
    }
    let mut observations = Vec::new();
    let mut observation_selections = Vec::new();
    for record in qualified.records() {
        let (view, selection) = component!(
            observation,
            Observation,
            authority::observation::Selection::new(record.identity.clone(), cutoff())
        );
        observations.push(view);
        observation_selections.push(selection);
    }
    let observation = observations
        .first()
        .ok_or(QObsFault::MissingRecord)?
        .clone();
    let observation_selection = observation_selections
        .first()
        .ok_or(QObsFault::MissingRecord)?
        .clone();
    let population_document = authority::population::derive(context, limits)?;
    let population = authority::population::read(population_document.bytes(), context, limits)?;
    documents.push((bundle::ComponentRole::Population, population_document));
    let (position, position_selection) = component!(
        position,
        Position,
        authority::position::Selection::new(
            profile.ledger(),
            id("clock:event-time"),
            id("1"),
            profile
                .exposure_order(qualified.records().len())
                .into_iter()
                .enumerate()
                .map(|(position, index)| {
                    let position = u64::try_from(position).map_err(|_| QObsFault::MissingRecord)?;
                    let record = qualified
                        .records()
                        .get(index)
                        .ok_or(QObsFault::MissingRecord)?;
                    Ok(authority::position::Position::new(
                        position,
                        record.identity.clone(),
                    ))
                })
                .collect::<Result<Vec<_>, QObsFault>>()?
        )
    );
    let (clock, clock_selection) = component!(
        clock,
        Clock,
        authority::clock::Selection::new(id("clock:event-time"), id("1"))
    );
    let interval = |lower, upper| {
        authority::partial::EventTimeInterval::new(
            id("clock:event-time"),
            id("1"),
            id("USD"),
            lower,
            upper,
            limits,
        )
    };
    let (partial, partial_selection) = component!(
        partial,
        Partial,
        authority::partial::Selection::new(
            record.identity.clone(),
            authority::partial::PossibilitySet::new(
                false,
                true,
                authority::partial::ValueReason::Known
            )?,
            interval(8, 12)?,
            Some(11)
        )
    );
    let (capture, capture_selection) = component!(
        capture,
        Capture,
        authority::capture::Selection::new(
            id("trigger:refund-request"),
            record.anchor.clone(),
            qualified
                .records()
                .iter()
                .enumerate()
                .map(|(index, record)| authority::capture::Binding::new(
                    profile.capture_id(index),
                    id("binding:refund"),
                    record.identity.clone()
                ))
                .collect()
        )
    );
    let (progress, progress_selection) = component!(
        progress,
        Progress,
        authority::progress::Selection::new(
            authority::clock::Selection::new(id("clock:event-time"), id("1")),
            vec![id("source:payments")],
            boundary.clone(),
            authority::OpenClosed::Closed,
            id("trigger:refund-request"),
            cutoff(),
            id("restoration:O1")
        )
    );
    let (closure, closure_selection) = component!(
        closure,
        Closure,
        authority::closure::Selection::new(
            id("clock:event-time"),
            id("1"),
            vec![id("source:payments")],
            boundary.clone(),
            authority::OpenClosed::Closed
        )
    );
    let (completeness, completeness_selection) = component!(
        completeness,
        Completeness,
        authority::completeness::Selection::new(
            id("boundary:O1"),
            boundary,
            qualified
                .scope()
                .members
                .iter()
                .map(|member| authority::completeness::Fact::new(
                    member.object_identity.clone(),
                    Some(member.record_identity.clone()),
                    authority::completeness::FactStatus::Available
                ))
                .collect()
        )
    );
    let proofs = authority::activation::AuthorityProofs::new(
        &capture,
        Some(&progress),
        Some(&closure),
        Some(&completeness),
    )?;
    let (activation, activation_selection) = component!(
        activation,
        Activation,
        authority::activation::Selection::new(
            authority::activation::ActivationSelection::new(
                id("obligation:refund"),
                record.binding_identity.clone(),
                id("trigger:refund-request"),
                record.identity.clone(),
                interval(8, 12)?,
                qualified
                    .records()
                    .iter()
                    .enumerate()
                    .map(|(index, record)| {
                        let ValueState::Present {
                            value_type,
                            canonical_value,
                        } = &record.value
                        else {
                            return Err(QObsFault::MissingRecord);
                        };
                        Ok(authority::activation::Capture::new(
                            profile.capture_id(index),
                            record.identity.clone(),
                            value_type.clone(),
                            canonical_value.clone(),
                            record.source_identity.clone(),
                        ))
                    })
                    .collect::<Result<Vec<_>, QObsFault>>()?
            ),
            authority::activation::ProgressSelection::new(
                interval(start, end - 1)?,
                interval(end, end)?
            ),
            interval(8, 12)?,
            interval(10, 20)?,
            proofs
        )
    );
    let (availability, availability_selection) = component!(
        availability,
        Availability,
        authority::availability::Selection::new(
            vec![profile.result()],
            vec![profile.result()],
            authority::availability::DependencyState::Available,
            authority::availability::DependencyState::Available
        )
    );
    let components = documents
        .iter()
        .map(|(role, document)| bundle::Component::from_document(*role, document))
        .collect::<authority::Result<Vec<_>>>()?;
    let selection = bundle::Selection::new(components, Vec::new());
    let publication = bundle::publish(context, &selection, None, limits)?;
    let bundle = bundle::read(
        publication.document().bytes(),
        context,
        &selection,
        None,
        limits,
    )?;
    let lineage_document = bundle::LineageView::from_views(&bundle, &[], limits)?;
    let lineage = bundle::read_lineage(lineage_document.document().bytes(), &bundle, &[], limits)?;
    let query_selection = query::Selection::new(
        lineage.document().identity().clone(),
        bundle.identity().clone(),
        bundle.revision(),
        population.identity().clone(),
        position.identity().clone(),
        progress.identity().clone(),
        closure.identity().clone(),
        completeness.identity().clone(),
        Some(capture.identity().clone()),
        Some(activation.identity().clone()),
        qualified.scope().population_identity.clone(),
        subject.scope_identity.clone(),
        qualified.scope().membership_rule_identity.clone(),
        id("ix://agent-ix/commerce/relationship/Order-shipment"),
        query::RootEndpoint::Source,
        b"ix://agent-ix/commerce/type/Order".to_vec(),
        b"order:O1".to_vec(),
        b"ix://agent-ix/commerce/type/Shipment".to_vec(),
        id("signal:refund"),
        query::DuplicatePolicy::OccurrencePreserving,
        query::QueryPlan::Count {
            identity: id("query:count-refunds"),
            predicate: query::Predicate::All,
        },
    );
    let evaluation = query::evaluate(&lineage, &query_selection, query_limits)?;
    Ok(RefundEvidence {
        qualified,
        authority,
        subject,
        documents,
        observation,
        observations,
        population,
        position,
        clock,
        partial,
        capture,
        progress,
        closure,
        completeness,
        activation,
        availability,
        publication,
        bundle,
        lineage,
        evaluation,
        limits,
        query_limits,
        selections: RefundSelections {
            observation: observation_selection,
            observations: observation_selections,
            position: position_selection,
            clock: clock_selection,
            partial: partial_selection,
            capture: capture_selection,
            progress: progress_selection,
            closure: closure_selection,
            completeness: completeness_selection,
            activation: activation_selection,
            availability: availability_selection,
            bundle: selection,
            query: query_selection,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    fn facts() -> OriginalConstructorFacts {
        serde_json::from_slice(include_bytes!(
            "../../tests/fixtures/i11/native-facade/inputs/original-constructor-facts.json"
        ))
        .expect("independent constructor facts")
    }

    #[test]
    #[trace("FSpec-FR-182-AC-5")]
    fn original_refund_facts_are_the_packet_constructor_facts() {
        let producer =
            include_bytes!("../../tests/fixtures/i11/native-facade/inputs/producer.json");
        let request = refund_request(producer, facts(), authority::Limits::owner_max())
            .expect("original constructor inputs");
        assert_eq!(request.binding.source_identity.as_str(), "source:payments");
        assert_eq!(request.binding.schema_identity.as_str(), "schema:refund/v1");
        assert_eq!(request.records.len(), 1);
        let record = &request.records[0];
        assert!(matches!(
            &record.value,
            ValueState::Present { canonical_value, .. } if canonical_value.as_str() == "12.00"
        ));
        assert_eq!(record.unit.as_str(), "USD");
        assert_eq!(record.event_time_nanos, 10);
        assert_eq!(record.ingestion_time_nanos, Some(11));

        let mut changed = facts();
        changed.record.canonical_value = "13.00".to_owned();
        let changed = refund_request(producer, changed, authority::Limits::owner_max())
            .expect("changed explicit constructor input");
        assert!(matches!(
            &changed.records[0].value,
            ValueState::Present { canonical_value, .. } if canonical_value == "13.00"
        ));

        let mut changed = facts();
        changed.record.anchor_nanos = 12;
        let changed = refund_request(producer, changed, authority::Limits::owner_max())
            .expect("changed explicit anchor input");
        assert_eq!(changed.records[0].anchor, Anchor::TimestampNanos(12));
        assert_eq!(changed.scope.members[0].anchor, Anchor::TimestampNanos(12));
    }

    #[test]
    #[trace("FSpec-FR-182-AC-5", "FSL-FR-1061-AC-4")]
    fn real_foreign_source_history_cannot_admit_original_canonical_refund_document() {
        let producer =
            include_bytes!("../../tests/fixtures/i11/native-facade/inputs/producer.json");
        let limits = authority::Limits::owner_max();
        let original = qualify_refund(producer, facts(), limits, query::Limits::owner_max())
            .expect("original independent owner chain");
        let mut request = refund_request(producer, facts(), limits)
            .expect("independent foreign-source constructor inputs");
        request.binding.source_identity = id("source:foreign");
        request.scope.observation_sources = vec![id("source:foreign")];
        for record in &mut request.records {
            record.source_identity = id("source:foreign");
            record.identity = authority::observation::record_identity(record, limits)
                .expect("real foreign-source record identity");
        }
        for (member, record) in request.scope.members.iter_mut().zip(&request.records) {
            member.record_identity = record.identity.clone();
        }
        authority::population::assign_request_identities(&mut request, limits)
            .expect("real foreign-source population identities");
        let foreign =
            admit_request(request).expect("independently consistent foreign-source native history");
        let subject = SubjectSelection {
            scope_identity: id("window:O1"),
            population_identity: foreign.scope().population_identity.clone(),
        };
        let context = Context::new(
            History::batch(&foreign),
            &original.authority,
            &subject,
            1,
            None,
        );
        let selection = authority::observation::Selection::new(
            foreign.records()[0].identity.clone(),
            authority::observation::CutoffSelection::new(
                id("clock:event-time"),
                id("1"),
                40,
                authority::observation::CutoffRule::IngestionTimeAtOrBefore,
                id("1"),
            ),
        );
        let error =
            authority::observation::read(original.observation.bytes(), context, &selection, limits)
                .expect_err(
                    "original canonical bytes must refuse foreign independent source context",
                );
        assert_eq!(error.code(), authority::ErrorCode::ExpectedMismatch);
        assert!(error.usage().wire_bytes > 0);
        assert_eq!(
            original.observation.payload().source_identity(),
            "source:payments"
        );
        assert_eq!(
            foreign.records()[0].source_identity.as_str(),
            "source:foreign"
        );
    }
}
