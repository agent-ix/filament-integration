// SPDX-License-Identifier: AGPL-3.0-or-later
//! The finite backend settles an integer modulus over inferred domains as supported with one Kani harness.

mod support;

use std::num::NonZeroU64;
use std::time::Duration;

use filament_contract_codegen::ProofCeilings;
use filament_driver::{
    build_registry, drive, CompileInput, FslCg, GenerationInput, KaniInput, ProviderManifest,
};
use fsl_foundation::SourceIdentity;
use fsl_replay::spine::SpineLimits;
use ix_trace_rs::trace;

fn finite_kani_registry() -> filament_driver::AdmittedRegistry {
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
    .expect("finite Kani provider registers")
}

#[test]
#[trace("TC-097", "IT-017-SC-04")]
pub(crate) fn inferred_modulus_domains_settle_supported_with_one_harness_without_execution() {
    let owner = support::request_owner::RequestOwner::new();
    let declaration = "function op using v(a: Int[0, 9], b: Int[1, 3]): Integer pure { a mod b }";
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
             profile v = \"filament.value.complete/v1\";\n{declaration}\n"
    );
    let driven = drive(
        &FslCg,
        CompileInput {
            source: SourceIdentity::new("agent-ix", "ir-669-div07"),
            path: "ir669-div07.native",
            bytes: source.as_bytes(),
            package_name: "ir-669-div07",
            packages: &fsl_model_intake::ModelPackageInput::new(),
            limits: SpineLimits::default(),
            cancel: owner.cancel.clone(),
        },
        &finite_kani_registry(),
        None,
        GenerationInput {
            kani: Some(KaniInput {
                ceilings: ProofCeilings {
                    memory_bytes: NonZeroU64::new(64 * 1024 * 1024).expect("positive ceiling"),
                    wall_clock: Duration::from_secs(30),
                },
                subject_path: "crate::subject",
                unwind: 1,
            }),
            scalar_execution: None,
        },
    )
    .expect("typed FSL division request reaches negotiation");
    assert_eq!(driven.settlements.len(), 1, "result bound");
    let filament_contract_codegen::SettlementDisposition::Supported { backend } = &driven
        .settlements[0]
        .backend
        .as_ref()
        .expect("backend settled")
        .disposition
    else {
        panic!(
            "a modulus claim settles supported (Codegen FR-057-AC-1): {:?}",
            driven.settlements
        );
    };
    assert_eq!(backend, "kani");
    let [item] = driven.generation().items.as_slice() else {
        panic!("one generated Kani item: {:?}", driven.generation().items);
    };
    let filament_contract_codegen::KindOutput::Kani { harness, .. } = &item.output else {
        panic!("expected Kani output, got {:?}", item.output);
    };
    let harness = harness
        .as_ref()
        .expect("supported modulus retains its one harness");
    let identity = &harness.identity;
    assert_eq!(identity.operation_identity, "filament.op.integer.mod");
    let ranges = identity
        .arguments
        .iter()
        .map(|argument| (argument.minimum, argument.maximum))
        .collect::<Vec<_>>();
    assert_eq!(ranges, [(0, 9), (1, 3)], "original operand domains");
    for operand in &identity.inferred_operands {
        let (lower, upper) = ranges[operand.position];
        assert_eq!(
            (operand.lower.as_str(), operand.upper.as_str()),
            (lower.to_string().as_str(), upper.to_string().as_str()),
            "inferred operand {} keeps its source domain",
            operand.position
        );
        assert!(
            driven.checked().term(&operand.source_node_id).is_some(),
            "inferred operand source belongs to the admitted package"
        );
    }
    assert!(driven.scalar_executions().is_empty(), "result bound");
}
