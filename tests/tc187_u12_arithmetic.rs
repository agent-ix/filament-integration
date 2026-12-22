// SPDX-License-Identifier: AGPL-3.0-or-later
//! Four original U12 arithmetic operations and canonical compound results.

#[path = "support/family_function_selection.rs"]
mod family_function_selection;
#[path = "support/generated_oracle.rs"]
mod generated_oracle;
#[path = "support/oracle_observation.rs"]
mod oracle_observation;
#[path = "support/tc187_p9_source.rs"]
mod source;
#[path = "support/mod.rs"]
mod support;

use filament_contract_ir::{CheckedNodeId, CheckedPackageV2, CheckedTerm};
use filament_eval::FamilyOutcome;
use filament_exact::{Integer, Outcome, Rational, Value};
use ix_trace_rs::trace;

#[trace(
    "TC-106",
    "IT-019-SC-04",
    "FSpec-TC-187",
    "FSpec-FR-142",
    "FSpec-FR-142-AC-6"
)]
#[test]
fn public_u12_arithmetic_values_have_their_canonical_compound_units() {
    source::bind(
        "U12",
        &["2 m * 3 s", "6 m / 2 s", "square `2 m`", "5 m / 5 m"],
        &["`6`", "`3`", "`4`", "`1`", "empty dimensionless"],
    );
    let cases = [
        ("product", "2 m * 3 s", 6_i64, vec![("m", 1_i64), ("s", 1)]),
        ("quotient", "6 m / 2 s", 3, vec![("m", 1), ("s", -1)]),
        ("square", "2 m ^ 2", 4, vec![("m", 2)]),
        ("dimensionless", "5 m / 5 m", 1, vec![]),
    ];
    let functions = cases
        .iter()
        .map(|(name, expression, _, _)| {
            format!("function {name} using v(): Boolean pure {{ {expression} = {expression} }}\n")
        })
        .collect::<String>();
    let original = source::original(&functions);
    for (name, _, expected, terms) in &cases {
        let owner = support::request_owner::RequestOwner::new();
        let expected_value = Rational::from_parts(
            &Integer::from(*expected),
            &Integer::from(1_i64),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("integer result admits");
        let evaluation = source::evaluate(&original, name, true, &owner);
        assert!(evaluation.losses.is_empty());
        assert!(evaluation.location.is_none());
        let FamilyOutcome::Evaluated(Outcome::Completed(Value::Quantity(actual))) =
            evaluation.outcome
        else {
            panic!("{name}: {:?}", evaluation.outcome);
        };
        assert_eq!(actual.magnitude(), &expected_value, "{name}");
        let terms = terms
            .iter()
            .map(|(unit, power)| (original.keys[*unit].clone(), Integer::from(*power)))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .collect::<Vec<_>>();
        let compound = original
            .units
            .compound_unit(&terms, &owner.bounds, &owner.workspace)
            .expect("owner canonical compound construction");
        assert_eq!(
            actual.unit(),
            &compound
                .id(
                    filament_canonical::Limits::new(4096),
                    &owner.bounds,
                    &owner.workspace,
                )
                .expect("compound identity admission")
                .expect("actual owner compound identity"),
            "{name}"
        );
        assert_eq!(
            actual.unit().compound_terms(),
            Some(terms.as_slice()),
            "{name} structural root terms"
        );
        let dimension_terms: &[(&str, i64)] = match *name {
            "product" => &[("Distance", 1), ("Duration", 1)],
            "quotient" => &[("Distance", 1), ("Duration", -1)],
            "square" => &[("Distance", 2)],
            "dimensionless" => &[],
            other => panic!("unexpected quantity operation {other}"),
        };
        let dimensions = dimension_terms
            .iter()
            .map(|(dimension, power)| (original.keys[*dimension].clone(), Integer::from(*power)))
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(
            compound
                .dimension()
                .exponents()
                .map(|(key, power)| {
                    (
                        key,
                        power
                            .checked_copy(&owner.bounds, &owner.workspace)
                            .expect("dimension exponent copies under request owner"),
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>(),
            dimensions,
            "{name} base-dimension map"
        );
        assert_eq!(
            compound
                .terms()
                .map(|(key, power)| {
                    (
                        key,
                        power
                            .checked_copy(&owner.bounds, &owner.workspace)
                            .expect("compound exponent copies under request owner"),
                    )
                })
                .collect::<Vec<_>>(),
            terms
        );
        if *name == "dimensionless" {
            assert_eq!(
                compound.dimension(),
                &filament_semantic_value::unit::Dimension::dimensionless()
            );
            assert!(compound.terms().next().is_none());
        }
        assert!(evaluation.location.is_none(), "{name} source locus");
    }
}
