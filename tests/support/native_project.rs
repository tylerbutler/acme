#![allow(dead_code)]

use std::fs;
use std::path::Path;

pub fn rust_cli(root: &Path) {
    fs::create_dir_all(root.join("src")).unwrap();
    for (name, contents) in [
        (
            "Cargo.toml",
            "[package]\nname='sample'\nversion='0.1.0'\nedition='2024'\nrust-version='1.88'\n",
        ),
        (
            "Cargo.lock",
            "version=4\n[[package]]\nname='sample'\nversion='0.1.0'\n",
        ),
        (
            "rust-toolchain.toml",
            "[toolchain]\nchannel='1.88'\ncomponents=['rustfmt','clippy']\n",
        ),
        ("src/main.rs", "fn main() {}\n"),
    ] {
        fs::write(root.join(name), contents).unwrap();
    }
}
