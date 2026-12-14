// SPDX-License-Identifier: AGPL-3.0-or-later
//! The composed lock has one owner for each shared type family and canonical encoder.

use std::{collections::BTreeSet, path::Path, process::Command};

use ix_trace_rs::trace;
use serde_json::Value;

#[test]
#[trace("IT-014-SC-01")]
fn composed_dependency_cohort_has_one_shared_type_identity() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()
        .expect("cargo metadata executes");
    assert!(
        output.status.success(),
        "locked cargo metadata: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("cargo metadata JSON");
    let packages = metadata["packages"].as_array().expect("package list");
    let sources = |name: &str| -> Vec<Option<&str>> {
        packages
            .iter()
            .filter(|package| package["name"].as_str() == Some(name))
            .map(|package| package["source"].as_str())
            .collect()
    };

    for (name, repository) in [
        ("filament-semantic-value", "filament-semantic-value"),
        ("filament-contract-model", "filament-contract-ir"),
        ("filament-contract-ir", "filament-contract-ir"),
        ("filament-contract-codegen", "filament-contract-codegen"),
        ("filament-contract-runtime", "filament-contract-runtime"),
        ("filament-spec-language", "filament-spec-language"),
        ("fsl-foundation", "filament-spec-language"),
        ("fsl-replay", "filament-spec-language"),
        (
            "filament-verification-contracts",
            "filament-verification-contracts",
        ),
    ] {
        let members = sources(name);
        assert_eq!(members.len(), 1, "{name} must have one package identity");
        assert!(
            members[0].is_some_and(|source| {
                source.starts_with(&format!("git+https://github.com/agent-ix/{repository}?"))
            }),
            "{name} must come from {repository}"
        );
    }

    // QSL-4634: FSL v0.3.0 resolves two quire-rs revisions and, through them, two
    // `agent-ix-semantic-schema` packages. The FSL fix is released in v0.3.1 and
    // removes this exception. Any other set fails.
    let excepted_sources: [(&str, &[&str]); 2] = [
        (
            "agent-ix-semantic-schema",
            &[
                "git+https://github.com/agent-ix/filament-core-data?rev=850129fa6b8499de5d61e6cf916c00838df18953#850129fa6b8499de5d61e6cf916c00838df18953",
                "git+https://github.com/agent-ix/filament-core-data?rev=18ea589c4154d7f9be37e4dfb60bc53e8b58bc20#18ea589c4154d7f9be37e4dfb60bc53e8b58bc20",
            ],
        ),
        (
            "quire-rs",
            &[
                "git+https://github.com/agent-ix/quire-rs?rev=1ee3800e7c5fab09aa6de2c0a54d645bf7478099#1ee3800e7c5fab09aa6de2c0a54d645bf7478099",
                "git+https://github.com/agent-ix/quire-rs?rev=222970fb32c7aaed30296240b0d907293953272e#222970fb32c7aaed30296240b0d907293953272e",
            ],
        ),
    ];
    // QSL-4634: the same exception, by revision. filament-core-data also owns the
    // extraction-frontend and semantic-ir packages at one further revision.
    let excepted_revisions: [(&str, &[&str]); 2] = [
        (
            "filament-core-data",
            &[
                "08e65e0d78730908016665e979fabb0b12d84bb4",
                "18ea589c4154d7f9be37e4dfb60bc53e8b58bc20",
                "850129fa6b8499de5d61e6cf916c00838df18953",
            ],
        ),
        (
            "quire-rs",
            &[
                "1ee3800e7c5fab09aa6de2c0a54d645bf7478099",
                "222970fb32c7aaed30296240b0d907293953272e",
            ],
        ),
    ];

    for (repository, expected_names) in [
        (
            "filament-canonical",
            &["filament-canonical", "filament-canonical-derive"][..],
        ),
        (
            "filament-spec-language",
            &["filament-spec-language", "fsl-foundation", "fsl-replay"][..],
        ),
        (
            "filament-contract-ir",
            &["filament-contract-model", "filament-contract-ir"][..],
        ),
        (
            "filament-core-data",
            &[
                "agent-ix-extraction-frontend",
                "agent-ix-semantic-ir",
                "agent-ix-semantic-schema",
            ][..],
        ),
        ("quire-rs", &["quire-rs"][..]),
    ] {
        for name in expected_names {
            if let Some((_, exact)) = excepted_sources
                .iter()
                .find(|(excepted, _)| excepted == name)
            {
                let actual = sources(name)
                    .into_iter()
                    .map(|source| source.expect("git source"))
                    .collect::<BTreeSet<_>>();
                assert_eq!(
                    actual,
                    exact.iter().copied().collect::<BTreeSet<_>>(),
                    "{name} must have exactly the QSL-4634 identities"
                );
                continue;
            }
            let members = sources(name);
            assert_eq!(members.len(), 1, "{name} must have one package identity");
            assert!(
                members[0].is_some_and(|source| {
                    source.starts_with(&format!("git+https://github.com/agent-ix/{repository}?"))
                }),
                "{name} must come from {repository}"
            );
        }
        let revisions = packages
            .iter()
            .filter_map(|package| package["source"].as_str())
            .filter(|source| {
                source.starts_with(&format!("git+https://github.com/agent-ix/{repository}?"))
            })
            .filter_map(|source| source.rsplit_once('#').map(|(_, revision)| revision))
            .collect::<BTreeSet<_>>();
        if let Some((_, exact)) = excepted_revisions
            .iter()
            .find(|(excepted, _)| *excepted == repository)
        {
            assert_eq!(
                revisions,
                exact.iter().copied().collect::<BTreeSet<_>>(),
                "{repository} must have exactly the QSL-4634 revisions"
            );
            continue;
        }
        assert_eq!(revisions.len(), 1, "{repository} must have one revision");
    }

    assert!(
        !packages
            .iter()
            .any(|package| package["name"].as_str() == Some("serde_json_canonicalizer")),
        "the canonical encoding dependency must have one authoritative owner"
    );
}
