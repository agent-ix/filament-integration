// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared request owners for composed integration routes.

use filament_exact::{Bounds, Cancel, CancelCause, StorageBudget, StorageClass, ValueLimits};

pub(crate) const TEST_INTEGER_BITS: u64 = 256;
pub(crate) const TEST_DECIMAL_DIGITS: u64 = 128;
pub(crate) const TEST_SCALE_EXPANSION: u64 = 256;
pub(crate) const TEST_TEXT_INPUT_BYTES: u64 = 4096;
pub(crate) const TEST_TEXT_SCALARS: u64 = 1024;
pub(crate) const TEST_NORMALIZED_SCALARS: u64 = 1024;
pub(crate) const TEST_UNIT_EDGES: u64 = 64;
pub(crate) const TEST_VALUE_OCCURRENCES: u64 = 256;
pub(crate) const TEST_WORKSPACE_BYTES: u64 = 1 << 26;

pub(crate) const fn test_value_limits() -> ValueLimits {
    ValueLimits {
        integer_bits: TEST_INTEGER_BITS,
        decimal_digits: TEST_DECIMAL_DIGITS,
        scale_expansion: TEST_SCALE_EXPANSION,
        text_input_bytes: TEST_TEXT_INPUT_BYTES,
        text_scalars: TEST_TEXT_SCALARS,
        normalized_scalars: TEST_NORMALIZED_SCALARS,
        unit_edges: TEST_UNIT_EDGES,
        value_occurrences: TEST_VALUE_OCCURRENCES,
    }
}

/// The one caller-owned cancellation, value-bound and storage context for a
/// composed request. Routes borrow the fields they own; tests do not recreate
/// an accounting context at each call.
pub(crate) struct RequestOwner {
    pub(crate) cancel: Cancel,
    pub(crate) bounds: Bounds,
    pub(crate) workspace: StorageBudget,
}

impl RequestOwner {
    pub(crate) fn new() -> Self {
        Self::with_limits(test_value_limits())
    }

    pub(crate) fn with_limits(limits: ValueLimits) -> Self {
        Self::with_cancel(limits, Cancel::new(), TEST_WORKSPACE_BYTES)
    }

    /// Build the one request owner with a caller-supplied cancellation handle
    /// and an explicit live workspace ceiling.
    pub(crate) fn with_cancel(limits: ValueLimits, cancel: Cancel, workspace_bytes: u64) -> Self {
        Self {
            bounds: Bounds::new(limits, cancel.clone()),
            cancel,
            workspace: StorageBudget::new(StorageClass::Workspace, workspace_bytes),
        }
    }

    pub(crate) fn cancelled(cause: CancelCause) -> Self {
        let owner = Self::new();
        owner.cancel.cancel(cause);
        owner
    }

    /// Start one FSL evaluator route over the same request bounds and
    /// workspace owner used by the integration route.
    pub(crate) fn eval_context(&self) -> fsl_eval::context::EvalContext<'_> {
        fsl_eval::context::EvalContext::route_root(
            &self.bounds,
            filament_eval::StorageLimits {
                pending_bytes: self.workspace.bound(),
                builder_bytes: self.workspace.bound(),
            },
            fsl_eval::context::StorageSettings {
                builder: "test.builder_bytes",
                pending: "test.pending_bytes",
            },
        )
    }

    /// Start an FSL route over the same request bounds and retained workspace.
    pub(crate) fn fsl_exec(&self) -> fsl_foundation::exec::Exec<'_> {
        fsl_foundation::exec::Exec::route_root(
            &self.bounds,
            fsl_foundation::exec::StorageOwner::new(self.workspace.clone(), "test.workspace_bytes"),
        )
    }
}

impl Default for RequestOwner {
    fn default() -> Self {
        Self::new()
    }
}
