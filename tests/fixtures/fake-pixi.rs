// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
// A real executable launcher lets subprocess tests run identically on Windows.
fn main() {
    let status = std::process::Command::new(std::env::var_os("FAKE_PIXI_PYTHON").unwrap())
        .arg(std::env::var_os("FAKE_PIXI_SCRIPT").unwrap())
        .args(std::env::args_os().skip(1))
        .status().unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
