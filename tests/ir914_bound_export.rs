// SPDX-License-Identifier: AGPL-3.0-or-later
//! IR-914: a FSL export refusal is withheld while bound siblings reach CG.
//! The injected refusal names one unbound model element because this
//! FSL-compiled fixture has no attachable abstraction relation. The test
//! checks that the driver preserves the exact typed refusal it receives.

mod support;

use std::cell::RefCell;
use std::fs;
use std::num::NonZeroU64;
use std::time::Duration;

use filament_checked::key::DeclarationKey;
use filament_contract_codegen::kani::generate::context::GenerationContext;
use filament_contract_codegen::{
    BackendKind, BackendProviderEnvelope, ContractItemSettlement, ContractNegotiationError,
    ContractRequestPosition, GenerationContexts, KindOutput, NegotiationDescriptor,
    ObligationDisposition, RoutedGeneration, RoutedGenerationError, RoutedGenerationItem,
};
use filament_contract_ir::{
    CheckedPackageDispatchResult, CheckedPackageEvidence, CheckedPackageReadLimits,
    CheckedPackageV2, ContractPackageV1,
};
use filament_driver::{
    CompileInput, Driven, DriverRefusal, FslCg, GenerationInput, KaniInput, ProviderManifest,
    Upstream, build_registry, drive,
};
use filament_eval::FamilyOutcome;
use filament_exact::{Bounds, Cancel, Integer, Outcome, StorageBudget, Value};
use filament_semantic_value::provenance::OccurrenceKey;
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::{QualifiedName, SourceIdentity};
use fsl_model_intake::{ModelPackageInput, package_input};
use fsl_package::{BoundItem, CheckedPackage, ExportRefusal, UnboundElement};
use fsl_replay::spine::{AdmittedModels, CheckedUnit, EmittedUnit, SpineLimits};
use fsl_route::Candidate;
use fsl_route::routing::RouteDisposition;
use fsl_semantics::check::AbstractionKey;
use fsl_semantics::value::DefinitionRole;
use ix_trace_rs::trace;

struct ExportVector {
    envelope_items: RefCell<Option<usize>>,
    positions: RefCell<Option<Vec<ContractRequestPosition>>>,
    mode: ExportMode,
    export_calls: RefCell<usize>,
    export_results: RefCell<Vec<Result<BoundItem, ExportRefusal>>>,
}

#[derive(Clone, Copy)]
enum ExportMode {
    Injected,
    Natural,
    ForceRelation,
}

impl ExportVector {
    fn observed(mode: ExportMode) -> Self {
        Self {
            envelope_items: RefCell::new(None),
            positions: RefCell::new(None),
            mode,
            export_calls: RefCell::new(0),
            export_results: RefCell::new(Vec::new()),
        }
    }

    fn natural() -> Self {
        Self::observed(ExportMode::Natural)
    }

    fn force_relation() -> Self {
        Self::observed(ExportMode::ForceRelation)
    }

    fn export_calls(&self) -> usize {
        *self.export_calls.borrow()
    }

    fn export_results(&self) -> Vec<Result<BoundItem, ExportRefusal>> {
        self.export_results.borrow().clone()
    }

    fn envelope_item_count(&self) -> usize {
        (*self.envelope_items.borrow()).expect("CG negotiated")
    }
}

fn unbound_fixture(item: &OccurrenceKey) -> ExportRefusal {
    let key = AbstractionKey::Object(DeclarationKey {
        package: "it013/domain".to_owned(),
        node: "missing-object".to_owned(),
    });
    ExportRefusal::Unbound {
        item: item.clone(),
        elements: vec![UnboundElement {
            package: key.package().to_owned(),
            key,
        }],
    }
}

impl Upstream for ExportVector {
    fn has_abstraction_relation(&self, package: &CheckedPackage) -> bool {
        match self.mode {
            ExportMode::Injected | ExportMode::ForceRelation => true,
            ExportMode::Natural => FslCg.has_abstraction_relation(package),
        }
    }

    fn export_bindings(
        &self,
        package: &CheckedPackage,
        items: &[OccurrenceKey],
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Vec<Result<BoundItem, ExportRefusal>>, filament_exact::Stop> {
        *self.export_calls.borrow_mut() += 1;
        let results = match self.mode {
            ExportMode::Natural | ExportMode::ForceRelation => {
                fsl_package::export_bindings(package, items, bounds, storage)?
            }
            ExportMode::Injected => {
                assert_eq!(items.len(), 3);
                items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        if index == 1 {
                            Err(unbound_fixture(item))
                        } else {
                            Ok(BoundItem {
                                item: item.clone(),
                                bindings: Vec::new(),
                                value_views: Vec::new(),
                            })
                        }
                    })
                    .collect()
            }
        };
        *self.export_results.borrow_mut() = results.clone();
        Ok(results)
    }

    fn compile(
        &self,
        source: SourceIdentity,
        path: &str,
        bytes: &[u8],
        package_name: &str,
        packages: &ModelPackageInput,
        limits: SpineLimits,
        cancel: &Cancel,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<(CheckedUnit, AdmittedModels, EmittedUnit), DriverRefusal> {
        FslCg.compile(
            source,
            path,
            bytes,
            package_name,
            packages,
            limits,
            cancel,
            bounds,
            storage,
        )
    }

    fn read_package(
        &self,
        emitted: &EmittedUnit,
        limits: CheckedPackageReadLimits,
        evidence: &CheckedPackageEvidence,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> CheckedPackageDispatchResult {
        FslCg.read_package(emitted, limits, evidence, bounds, storage)
    }

    fn backend_kind(&self, descriptor: &NegotiationDescriptor) -> Option<BackendKind> {
        FslCg.backend_kind(descriptor)
    }

    fn negotiate(
        &self,
        source: &CheckedPackageV2,
        package: &ContractPackageV1,
        positions: &[ContractRequestPosition],
        envelope: &BackendProviderEnvelope,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Vec<ContractItemSettlement>, Box<ContractNegotiationError>> {
        *self.envelope_items.borrow_mut() = Some(envelope.items.len());
        *self.positions.borrow_mut() = Some(positions.to_vec());
        FslCg.negotiate(source, package, positions, envelope, bounds, storage)
    }

    fn route<'d>(&self, dispositions: &'d [RouteDisposition]) -> Vec<Option<&'d Candidate>> {
        FslCg.route(dispositions)
    }

    fn generate(
        &self,
        context: &mut GenerationContext,
        source: &CheckedPackageV2,
        package: &ContractPackageV1,
        positions: &[ContractRequestPosition],
        routed: &[RoutedGenerationItem],
        contexts: &GenerationContexts<'_>,
    ) -> Result<RoutedGeneration, RoutedGenerationError> {
        FslCg.generate(context, source, package, positions, routed, contexts)
    }
}

#[test]
#[trace("IT-013-SC-01")]
fn refused_binding_is_withheld_as_bound_siblings_flow_to_codegen() {
    let root = DefinitionRole::Root.identity();
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"{root}\";\n\
         function a using v(x: Int[0, 9]): Int[-9, 0] pure {{ -x }}\n\
         function b using v(y: Int[0, 9]): Int[-9, 0] pure {{ -y }}\n\
         function c using v(z: Int[0, 9]): Int[-9, 0] pure {{ -z }}\n"
    );
    let registry = kani_registry();
    let export = ExportVector::observed(ExportMode::Injected);
    let owner = support::request_owner::RequestOwner::new();
    let driven = drive(
        &export,
        CompileInput {
            source: SourceIdentity::new("agent-ix", "ir914-integration"),
            path: "ir914.native",
            bytes: source.as_bytes(),
            package_name: "agent-ix/it-013",
            packages: &fsl_model_intake::ModelPackageInput::new(),
            limits: SpineLimits::default(),
            cancel: owner.cancel.clone(),
        },
        &registry,
        None,
        GenerationInput {
            kani: Some(KaniInput {
                ceilings: filament_contract_codegen::ProofCeilings {
                    memory_bytes: NonZeroU64::new(64 * 1024 * 1024).expect("positive ceiling"),
                    wall_clock: Duration::from_secs(30),
                },
                subject_path: "crate::subject",
                unwind: 1,
            }),
            scalar_execution: None,
        },
    )
    .expect("a per-item export refusal does not refuse the run");
    assert_eq!(export.envelope_item_count(), 2);
    let positions = export.positions.borrow();
    let positions = positions.as_ref().expect("CG received request positions");
    let driver_roles = positions
        .iter()
        .filter_map(|position| match position {
            ContractRequestPosition::DriverItem { .. } => Some("bound"),
            ContractRequestPosition::Excluded { .. } => Some("excluded"),
            ContractRequestPosition::ContextRoot { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(driver_roles, ["bound", "excluded", "bound"]);
    assert_eq!(
        driven
            .settlements
            .iter()
            .map(|item| item.request_index)
            .collect::<Vec<_>>(),
        [0, 2]
    );
    assert_eq!(
        driven
            .settlements
            .iter()
            .map(|item| item
                .backend
                .as_ref()
                .expect("bound item settles")
                .request_index)
            .collect::<Vec<_>>(),
        [0, 2]
    );
    assert_eq!(driven.item_refusals.len(), 1);
    assert_eq!(driven.item_refusals[0].request_index, 1);
    assert_eq!(
        driven.item_refusals[0].refusal,
        unbound_fixture(driven.request_items[1].occurrence())
    );
    assert_eq!(
        driven.item_refusals[0].occurrence,
        *driven.request_items[1].occurrence()
    );
    assert_eq!(
        driven
            .generation()
            .items
            .iter()
            .map(|item| item.request_index)
            .collect::<Vec<_>>(),
        [0, 2],
        "both bound siblings generate and the refused item does not"
    );
}

fn kani_registry() -> filament_driver::AdmittedRegistry {
    build_registry(&[ProviderManifest {
        identity: "kani".to_owned(),
        advertises: vec![(
            Some("value-validity".to_owned()),
            Some("bounded".to_owned()),
        )],
        domains: Some(vec!["integer".to_owned()]),
        bounds: None,
        wire: None,
        fairness_kinds: None,
    }])
    .expect("Kani provider registers")
}

fn generation_input() -> GenerationInput<'static> {
    GenerationInput {
        kani: Some(KaniInput {
            ceilings: filament_contract_codegen::ProofCeilings {
                memory_bytes: NonZeroU64::new(64 * 1024 * 1024).expect("positive ceiling"),
                wall_clock: Duration::from_secs(30),
            },
            subject_path: "crate::subject",
            unwind: 1,
        }),
        scalar_execution: None,
    }
}

fn compile_input<'a>(
    source: &'a str,
    packages: &'a ModelPackageInput,
    owner: &support::request_owner::RequestOwner,
) -> CompileInput<'a> {
    CompileInput {
        source: SourceIdentity::new("agent-ix", "ir914-export-observation"),
        path: "ir914.native",
        bytes: source.as_bytes(),
        package_name: "agent-ix/it-013",
        packages,
        limits: SpineLimits::default(),
        cancel: owner.cancel.clone(),
    }
}

fn integer_siblings_source() -> String {
    let root = DefinitionRole::Root.identity();
    format!(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"{root}\";\n\
         function a using v(x: Int[0, 9]): Int[1, 10] pure {{ x + 1 }}\n\
         function b using v(y: Int[0, 9]): Int[1, 10] pure {{ y + 1 }}\n\
         function c using v(z: Int[0, 9]): Int[1, 10] pure {{ z + 1 }}\n"
    )
}

fn mixed_model_source() -> (String, ModelPackageInput) {
    let root = support::fsl_root().join("tests/fixtures");
    let path = root.join("spine-model.semantic-ir.json");
    let document = fs::read(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let owner = support::request_owner::RequestOwner::new();
    let packages = package_input([document.as_slice()], &owner.bounds, &owner.workspace)
        .expect("FSL fixture declares one model identity");
    let source_path = root.join("spine-model.native");
    let selected_source =
        fs::read_to_string(&source_path).unwrap_or_else(|error| panic!("{source_path:?}: {error}"));
    let selection = selected_source
        .split_once("function keep")
        .expect("FSL fixture contains its model selection")
        .0;
    let source = format!(
        "{selection}\
         function a using v(x: Int[0, 9]): Int[1, 10] pure {{ x + 1 }}\n\
         function b using v(y: M::Widget): Integer pure {{ deref(y).code + 1 }}\n\
         function c using v(z: Int[0, 9]): Int[1, 10] pure {{ z + 1 }}\n"
    );
    (source, packages)
}

#[test]
#[trace("IT-013-SC-07")]
fn relationless_production_flow_skips_export_and_sends_every_item_to_codegen() {
    let source = integer_siblings_source();
    let registry = kani_registry();
    let upstream = ExportVector::natural();
    let owner = support::request_owner::RequestOwner::new();
    let driven = drive(
        &upstream,
        compile_input(&source, &ModelPackageInput::new(), &owner),
        &registry,
        None,
        generation_input(),
    )
    .expect("relationless production flow completes");
    assert!(!FslCg.has_abstraction_relation(driven.package().package()));
    assert_eq!(upstream.export_calls(), 0);
    assert!(driven.item_refusals.is_empty());
    assert_eq!(driven.request_items.len(), 3);
    assert_eq!(upstream.envelope_item_count(), 3);
    assert_eq!(driven.generation().items.len(), 3);
}

#[test]
#[trace("IT-013-SC-08")]
fn real_fsl_export_refusal_is_withheld_before_codegen() {
    let (source, packages) = mixed_model_source();
    let registry = kani_registry();
    let upstream = ExportVector::force_relation();
    let owner = support::request_owner::RequestOwner::new();
    let driven = drive(
        &upstream,
        compile_input(&source, &packages, &owner),
        &registry,
        None,
        generation_input(),
    )
    .expect("real per-item FSL export refusal leaves siblings running");
    assert!(!FslCg.has_abstraction_relation(driven.package().package()));
    assert_eq!(upstream.export_calls(), 1);
    let results = upstream.export_results();
    assert_eq!(
        results.len(),
        3,
        "FSL export results: {results:?}; driver items: {:?}",
        driven.request_items
    );
    // FR-075 orders requests by occurrence key, not function source position.
    // Identify the model-reading item from the admitted fixture, independently
    // of the export result and the driver's refusal partition.
    let graph = driven.package().package().checker_record();
    let ordered_keys = graph.requirements().keys().cloned().collect::<Vec<_>>();
    assert_eq!(
        driven
            .request_items
            .iter()
            .map(|item| item.occurrence().clone())
            .collect::<Vec<_>>(),
        ordered_keys
    );
    let widget = AbstractionKey::Object(DeclarationKey {
        package: "acme/orders".to_owned(),
        node: "ix://acme/orders/Widget".to_owned(),
    });
    let referenced_elements = ordered_keys
        .iter()
        .map(|key| {
            graph
                .item_elements(key, &owner.bounds, &owner.workspace)
                .expect("the occurrence names an admitted requirement")
                .expect("the occurrence has a reference entry")
                .expect("the fixture's referenced declarations are admitted")
        })
        .collect::<Vec<_>>();
    let widget_indices = referenced_elements
        .iter()
        .enumerate()
        .filter_map(|(index, elements)| elements.contains(&widget).then_some(index))
        .collect::<Vec<_>>();
    assert_eq!(widget_indices.len(), 1, "exactly function b reads Widget");
    let refused_index = widget_indices[0];
    assert_eq!(
        referenced_elements[refused_index]
            .iter()
            .cloned()
            .collect::<Vec<_>>(),
        std::slice::from_ref(&widget)
    );
    let expected_refusal = ExportRefusal::Unbound {
        item: ordered_keys[refused_index].clone(),
        elements: vec![UnboundElement {
            package: "acme/orders".to_owned(),
            key: widget,
        }],
    };
    assert_eq!(results[refused_index], Err(expected_refusal.clone()));
    let healthy_indices = (0..ordered_keys.len())
        .filter(|index| *index != refused_index)
        .collect::<Vec<_>>();
    assert_eq!(healthy_indices.len(), 2);
    for index in &healthy_indices {
        assert!(referenced_elements[*index].is_empty());
        assert_eq!(
            results[*index],
            Ok(BoundItem {
                item: ordered_keys[*index].clone(),
                bindings: Vec::new(),
                value_views: Vec::new(),
            })
        );
    }
    assert_eq!(upstream.envelope_item_count(), 2);
    assert_eq!(driven.item_refusals.len(), 1);
    assert_eq!(driven.item_refusals[0].request_index, refused_index);
    assert_eq!(
        driven.item_refusals[0].occurrence,
        ordered_keys[refused_index]
    );
    assert_eq!(driven.item_refusals[0].refusal, expected_refusal);
    assert_eq!(
        driven.item_refusals[0].refusal,
        results[refused_index].as_ref().unwrap_err().clone()
    );
    assert_eq!(
        driven
            .generation()
            .items
            .iter()
            .map(|item| item.request_index)
            .collect::<Vec<_>>(),
        healthy_indices,
        "both model-free siblings generate and the Widget refusal is withheld"
    );
}

fn drive_integer_step() -> Driven<'static> {
    let root = DefinitionRole::Root.identity();
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"{root}\";\n\
         function step using v(x: Int[0, 9]): Int[1, 10] pure {{ x + 1 }}\n"
    );
    let registry = kani_registry();
    let owner = support::request_owner::RequestOwner::new();
    drive(
        &FslCg,
        CompileInput {
            source: SourceIdentity::new("agent-ix", "it013-kani"),
            path: "it013.native",
            bytes: source.as_bytes(),
            package_name: "agent-ix/it-013",
            packages: &fsl_model_intake::ModelPackageInput::new(),
            limits: SpineLimits::default(),
            cancel: owner.cancel.clone(),
        },
        &registry,
        None,
        GenerationInput {
            kani: Some(KaniInput {
                ceilings: filament_contract_codegen::ProofCeilings {
                    memory_bytes: NonZeroU64::new(16 * 1024 * 1024 * 1024)
                        .expect("positive ceiling"),
                    wall_clock: Duration::from_secs(600),
                },
                subject_path: "crate::subject",
                unwind: 4,
            }),
            scalar_execution: None,
        },
    )
    .expect("integer addition drives")
}

#[test]
#[trace("IT-013-SC-04")]
fn qsl_integer_addition_reaches_a_supported_kani_harness() {
    let driven = drive_integer_step();
    let [item] = driven.generation().items.as_slice() else {
        panic!("one generated Kani item: {:?}", driven.generation().items);
    };
    let KindOutput::Kani { record, harness } = &item.output else {
        panic!("expected Kani output, got {:?}", item.output);
    };
    assert!(matches!(
        record.disposition,
        ObligationDisposition::Supported { .. }
    ));
    assert!(
        harness.is_some(),
        "supported item retains the scalar harness"
    );

    let owner =
        crate::support::request_owner::RequestOwner::with_limits(filament_exact::ValueLimits {
            integer_bits: 64,
            decimal_digits: 20,
            scale_expansion: 20,
            text_input_bytes: 1024,
            text_scalars: 1024,
            normalized_scalars: 1024,
            unit_edges: 100,
            value_occurrences: 100,
        });
    let native = driven
        .package()
        .package()
        .call(
            &QualifiedName::unqualified("step", &owner.bounds, &owner.workspace)
                .expect("checked function name"),
            vec![Value::Integer(Integer::from(4_i64))],
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut owner.eval_context(),
        )
        .expect("FSL evaluates the checked function");
    assert!(matches!(
        native.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value)))
            if value == Integer::from(5_i64)
    ));
}

#[test]
#[trace("IT-013-SC-05")]
#[ignore = "real Kani lane: run serially after the normal integration gate"]
fn qsl_integer_addition_matches_the_direct_integer_result() {
    let driven = drive_integer_step();
    let owner = crate::support::request_owner::RequestOwner::new();
    let qsl = driven
        .package()
        .package()
        .call(
            &QualifiedName::unqualified("step", &owner.bounds, &owner.workspace)
                .expect("checked function name"),
            vec![Value::Integer(Integer::from(4_i64))],
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut owner.eval_context(),
        )
        .expect("FSL evaluates the checked function");
    let FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(qsl_value))) = qsl.outcome
    else {
        panic!("FSL must complete integer addition");
    };
    assert_eq!(qsl_value, Integer::from(5_i64));
    owner
        .bounds
        .check(filament_exact::LimitKind::IntegerBits, 3)
        .expect("native integer result fits the request bound");
    let native_value = Integer::from(4_i64 + 1_i64);
    assert_eq!(native_value, qsl_value);
}

#[test]
#[trace("IT-013-SC-06")]
fn bounded_integer_addition_stops_when_result_exceeds_value_limit() {
    let driven = drive_integer_step();
    let owner =
        crate::support::request_owner::RequestOwner::with_limits(filament_exact::ValueLimits {
            integer_bits: 2,
            ..crate::support::request_owner::test_value_limits()
        });
    let stopped = driven
        .package()
        .package()
        .call(
            &QualifiedName::unqualified("step", &owner.bounds, &owner.workspace)
                .expect("checked function name"),
            vec![Value::Integer(Integer::from(3_i64))],
            &fsl_semantics::model::object_environment::ObjectEnvironment::default(),
            &mut owner.eval_context(),
        )
        .expect("the bounded source evaluation route starts");
    assert!(matches!(
        stopped.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: filament_exact::LimitKind::IntegerBits,
            bound: 2,
            ..
        }))
    ));
}
