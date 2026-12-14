// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FSpec FR-835: the admitted, immutable effect adapter manifest.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

/// The only admitted manifest contract version.
pub const MANIFEST_VERSION: &str = "filament.effect-adapter/v1";

/// One closed operation entry.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestOperation {
    /// The FR-822 record's `operation` text this entry admits.
    pub operation: String,
    /// The external effect requested for that operation.
    pub effect: String,
    /// The exact grant scope text.
    pub scope: String,
    /// Rights a grant must hold.
    pub rights: Vec<String>,
    /// Trusted approver identities.
    pub approvers: Vec<String>,
    /// Observation authority whose recordings may establish the effect.
    pub observer: String,
}

/// An admitted FR-835 manifest.
/// Only [Self::admit] constructs this wrapper. Callers may inspect entries
/// but cannot replace a validated operation or deserialize around admission.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct EffectAdapterManifest(ManifestDocument);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ManifestDocument {
    contract_version: String,
    adapter: String,
    operations: Vec<ManifestOperation>,
}

/// Why a manifest document was refused `ManifestInvalid`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ManifestInvalid {
    /// The bytes are not the canonical encoding of one JSON document.
    #[error("manifest bytes are not canonical")]
    NotCanonical,
    /// A member is unknown, missing or of the wrong kind.
    #[error("manifest member set or kind is invalid")]
    Members,
    /// `contract_version` is not [`MANIFEST_VERSION`].
    #[error("manifest contract version is not {MANIFEST_VERSION}")]
    Version,
    /// An array or text that must be nonempty is empty.
    #[error("manifest array or text is empty")]
    Empty,
    /// Two entries name the same operation.
    #[error("manifest names one operation twice")]
    DuplicateOperation,
    /// One `rights` or `approvers` array repeats a text.
    #[error("manifest repeats a right or approver")]
    RepeatedText,
}

impl EffectAdapterManifest {
    /// Admit canonical manifest bytes, refusing before any authorization,
    /// store write or transport call.
    #[implements("FSpec-FR-835-AC-1")]
    pub fn admit(bytes: &[u8], max_bytes: u64) -> Result<Self, ManifestInvalid> {
        let document = filament_canonical::read(bytes, max_bytes)
            .map_err(|_| ManifestInvalid::NotCanonical)?;
        let encoded =
            filament_canonical::to_vec(&document, filament_canonical::Limits::new(max_bytes))
                .map_err(|_| ManifestInvalid::NotCanonical)?;
        if encoded != bytes {
            return Err(ManifestInvalid::NotCanonical);
        }
        let manifest: ManifestDocument =
            serde_json::from_slice(bytes).map_err(|_| ManifestInvalid::Members)?;
        // Serde also accepts positional arrays for structs. The manifest and
        // each entry must have the named members of their object encoding.
        let typed = serde_json::to_value(&manifest).map_err(|_| ManifestInvalid::Members)?;
        if filament_canonical::to_vec(&typed, filament_canonical::Limits::new(max_bytes))
            .map_err(|_| ManifestInvalid::Members)?
            != bytes
        {
            return Err(ManifestInvalid::Members);
        }
        manifest.validate()?;
        Ok(Self(manifest))
    }

    /// Adapter identity.
    pub fn adapter(&self) -> &str {
        &self.0.adapter
    }

    /// The entry admitting `operation`.
    #[implements("FSpec-FR-835-AC-2")]
    pub fn entry(&self, operation: &str) -> Option<&ManifestOperation> {
        self.0
            .operations
            .iter()
            .find(|entry| entry.operation == operation)
    }
}

impl ManifestDocument {
    #[implements("FSpec-FR-835-AC-1")]
    fn validate(&self) -> Result<(), ManifestInvalid> {
        if self.contract_version != MANIFEST_VERSION {
            return Err(ManifestInvalid::Version);
        }
        if self.adapter.is_empty() || self.operations.is_empty() {
            return Err(ManifestInvalid::Empty);
        }
        let mut operations = BTreeSet::new();
        for entry in &self.operations {
            let texts = [
                &entry.operation,
                &entry.effect,
                &entry.scope,
                &entry.observer,
            ];
            if texts.iter().any(|text| text.is_empty())
                || entry.rights.is_empty()
                || entry.approvers.is_empty()
                || entry
                    .rights
                    .iter()
                    .chain(&entry.approvers)
                    .any(String::is_empty)
            {
                return Err(ManifestInvalid::Empty);
            }
            if !distinct(&entry.rights) || !distinct(&entry.approvers) {
                return Err(ManifestInvalid::RepeatedText);
            }
            if !operations.insert(entry.operation.as_str()) {
                return Err(ManifestInvalid::DuplicateOperation);
            }
        }
        Ok(())
    }
}

fn distinct(texts: &[String]) -> bool {
    let mut seen = BTreeSet::new();
    texts.iter().all(|text| seen.insert(text.as_str()))
}
