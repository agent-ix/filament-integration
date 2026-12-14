//! Version-locked composition and integration runtime for Filament V1.
#![recursion_limit = "256"] // The correspondence record is one large `json!` object.

pub mod effect;
pub mod i11;
pub mod temporal;
