#!/bin/sh
set -eu

# Install with: cargo install cargo-cyclonedx --version 0.5.9 --locked
# The packaged/attested CLI is the `amec` binary, so publish the `amec` crate's
# SBOM (written next to crates/amec/Cargo.toml) rather than the library's.
cargo cyclonedx --manifest-path Cargo.toml --format json --spec-version 1.5
mv crates/amec/amec.cdx.json bom.json
