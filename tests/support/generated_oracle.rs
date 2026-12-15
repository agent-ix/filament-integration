// SPDX-License-Identifier: AGPL-3.0-or-later
//! IT-019 drivers that need only the shared observation dependencies.

use filament_contract_codegen::Artifact;

#[path = "native_oracle.rs"]
mod native_oracle;

/// Run an observation driver without additional dev-dependencies.
pub(crate) fn execute(artifacts: &[Artifact], driver: &str) -> Vec<String> {
    native_oracle::execute_with(artifacts, driver, "")
}
