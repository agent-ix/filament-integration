// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-016 / TC-096: the exact consumer refuses an oversized producer unit identity.

mod support;

use std::collections::BTreeMap;

use crate::support::request_owner::RequestOwner;
use filament_canonical::Limits;
use filament_exact::{Integer, Outcome, Quantity, Rational, ValueLimits};
use filament_semantic_value::{
    quantity::{HandoffRefusal, QuantityTarget, QuantityUnit, UnitScope, convert_quantity},
    semantic_node::IdentityRefusal,
    unit::{DimensionNode, NominalUnitForm, UnitGraph, UnitNode},
};
use fsl_foundation::SourceIdentity;
use fsl_replay::{CompileRequest, CompileUnit, ReplayLimits, StageLimits};
use ix_trace_rs::trace;

/// Thirty-two real roots share one normalized base dimension. Their producer
/// identities each retain the package name, so the combined target crosses
/// the native identity byte limit without a synthetic key.
fn source() -> String {
    let declarations = (0..32)
        .map(|index| {
            format!(
                "dimension Derived{index} = Length;\n\
                 unit root{index} : Derived{index} = rational(1, 1);\n"
            )
        })
        .collect::<String>();
    format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         dimension Length;\n\
         unit anchor : Length = rational(1, 1);\n\
         {declarations}\
         function keep using v(): Boolean pure {{ true }}\n"
    )
}

fn retained_graph(context: &fsl_replay::AdmittedContext, owner: &RequestOwner) -> UnitGraph {
    let table = context.unit_table();
    let dimensions = context
        .dimensions()
        .map(|dimension| {
            let nominal = table
                .nominal_node(dimension.node())
                .expect("FSL held dimension");
            let NominalUnitForm::Dimension { terms, .. } = &nominal.form else {
                panic!("FSL dimension has dimension facts")
            };
            let terms = terms
                .iter()
                .map(|(key, power)| {
                    Ok((
                        key.clone(),
                        power
                            .checked_copy(&owner.bounds, &owner.workspace)
                            .expect("copy admitted dimension exponent"),
                    ))
                })
                .collect::<Result<Vec<_>, filament_exact::Stop>>()
                .expect("copy admitted dimension terms");
            (
                nominal.key.clone(),
                DimensionNode::checked(terms, nominal.declaration.clone())
                    .expect("FSL checked the dimension"),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let units = context
        .units()
        .map(|unit| {
            let nominal = table.nominal_node(unit.node()).expect("FSL held unit");
            let NominalUnitForm::Unit {
                dimension,
                target,
                scale,
                offset,
            } = &nominal.form
            else {
                panic!("FSL unit has unit facts")
            };
            (
                nominal.key.clone(),
                UnitNode::checked(
                    dimension.clone(),
                    target.clone(),
                    scale
                        .checked_copy(&owner.bounds, &owner.workspace)
                        .expect("copy admitted unit scale"),
                    offset
                        .checked_copy(&owner.bounds, &owner.workspace)
                        .expect("copy admitted unit offset"),
                    nominal.declaration.clone(),
                )
                .expect("FSL checked the unit"),
            )
        })
        .collect::<BTreeMap<_, _>>();
    UnitGraph::from_checked_nodes(&dimensions, &units, &owner.bounds, &owner.workspace)
        .expect("retained FSL graph is valid")
}

#[test]
#[trace("IT-016-SC-03", "IT-016-SC-05", "TC-096", "FR-275-AC-23")]
fn retained_fsl_roots_refuse_only_at_exact_identity_handoff() {
    let package_name = "p".repeat(16_777_216 / 32);
    let source = source();
    let limits = ValueLimits {
        text_input_bytes: 32 * 1024 * 1024,
        text_scalars: 32 * 1024 * 1024,
        normalized_scalars: 32 * 1024 * 1024,
        ..support::request_owner::test_value_limits()
    };
    let owner = RequestOwner::with_cancel(limits, filament_exact::Cancel::new(), 64 * 1024 * 1024);
    let compiled = fsl_replay::compile_admitted(
        CompileRequest::new(
            CompileUnit {
                source: SourceIdentity::new("test", "it-016-retained-units"),
                package_name,
                path: "it-016-retained-units.native",
                bytes: source.as_bytes(),
            },
            &fsl_model_intake::ModelPackageInput::new(),
            &fsl_replay::spine::DependencyInput::default(),
            StageLimits::default(),
            ReplayLimits::default(),
        ),
        &owner.fsl_exec(),
    )
    .expect("FSL admits the authored source");
    let context = compiled.context();
    let mut roots = context
        .units()
        .filter(|unit| {
            unit.qualified_name()
                .last()
                .is_some_and(|name| name.as_str().starts_with("root"))
        })
        .map(|unit| unit.node().clone())
        .collect::<Vec<_>>();
    roots.sort();
    assert_eq!(roots.len(), 32);
    assert!(
        roots
            .iter()
            .all(|root| root.view().package() == context.package_name().as_str())
    );

    let graph = retained_graph(context, &owner);
    let terms = roots
        .into_iter()
        .enumerate()
        .map(|(index, root)| (root, Integer::from(if index < 16 { 1_i64 } else { -1_i64 })))
        .collect::<Vec<_>>();
    let target = QuantityUnit::Compound(
        graph
            .compound_unit(&terms, &owner.bounds, &owner.workspace)
            .expect("FSL roots form a compound target"),
    );
    assert!(target.dimension().is_dimensionless());
    let source_unit = QuantityUnit::Compound(
        graph
            .compound_unit(&[], &owner.bounds, &owner.workspace)
            .expect("empty unit"),
    );
    let source_id = source_unit
        .id(Limits::new(16_777_216), &owner.bounds, &owner.workspace)
        .expect("empty identity encoding completes")
        .expect("empty identity fits");
    let mut table = context
        .unit_table()
        .checked_copy(&owner.bounds, &owner.workspace)
        .expect("copy the admitted unit table under the request owner");
    table
        .insert(source_unit, &owner.bounds, &owner.workspace)
        .expect("empty identity insertion completes")
        .expect("empty source is held");
    let one = Integer::one();
    let source_value = Rational::from_parts(&one, &one, &owner.bounds, &owner.workspace)
        .expect("one rational fits");
    let source = Quantity::new(source_value, source_id);
    let scope = UnitScope::new(&table);
    let Outcome::Completed(conversion) = convert_quantity(
        scope.resolve(&source).expect("source resolves"),
        &target,
        &QuantityTarget::Exact,
        &owner.bounds,
        &owner.workspace,
    )
    .expect("normalized dimensions agree") else {
        panic!("exact conversion completes before identity encoding")
    };
    let Err(HandoffRefusal::Identity(IdentityRefusal::InputBytes { bound, required })) = conversion
        .identified_quantity(Limits::new(16_777_216), &owner.bounds, &owner.workspace)
        .expect("identity handoff encoding completes")
    else {
        panic!("the consumer's actual handoff refuses oversized identity bytes")
    };
    assert_eq!(bound, 16_777_216);
    assert!(required > bound);
    assert!(scope.into_formed().ids().next().is_none());
}
