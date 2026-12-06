// SPDX-License-Identifier: AGPL-3.0-or-later
//! Run test-owned Cargo children through the shared build admission tool.

use std::{path::Path, process::Command};

/// Inherit the outer ix-build lease and preserve its selected compiler.
pub(crate) fn command() -> Command {
    // A temporary child directory must not reselect an ambient rustup compiler.
    let cargo = Path::new(env!("CARGO"));
    let compiler = cargo.with_file_name(format!("rustc{}", std::env::consts::EXE_SUFFIX));
    assert!(
        compiler.is_file(),
        "the selected Cargo toolchain contains rustc"
    );
    let mut command = Command::new("cargo");
    command
        .env("RUSTC", compiler)
        .env("CARGO_BUILD_JOBS", "4")
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_PROFILE_TEST_DEBUG", "0");
    command
}
