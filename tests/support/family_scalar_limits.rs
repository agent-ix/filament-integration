// SPDX-License-Identifier: AGPL-3.0-or-later
//! Scalar allowances shared by the generated family observations.

use filament_exact::ValueLimits;

/// Finite value limits shared by the generated scalar-family observations.
pub const fn limits() -> ValueLimits {
    ValueLimits {
        integer_bits: 1024,
        decimal_digits: 1024,
        scale_expansion: 1024,
        text_input_bytes: 1024,
        text_scalars: 1024,
        normalized_scalars: 1024,
        unit_edges: 1024,
        value_occurrences: 1024,
    }
}
