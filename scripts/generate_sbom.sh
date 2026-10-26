#!/bin/sh
set -eu

# Install with: cargo install cargo-cyclonedx --version 0.5.9 --locked
cargo cyclonedx --manifest-path Cargo.toml --format json --spec-version 1.5
mv ame-ui.cdx.json bom.json
