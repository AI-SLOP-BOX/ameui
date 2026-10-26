# Dependency and build records

## Dependency policy

The repository checks RustSec advisories, duplicate and wildcard dependency
policies, accepted licenses, and package sources with `cargo deny`. Run the
same four checks locally with:

```sh
cargo deny check advisories bans licenses sources
```

The policy is in `deny.toml`; dependency update PRs are opened weekly by
Dependabot for Cargo and GitHub Actions.

## Software bill of materials

Generate a CycloneDX 1.5 JSON bill of materials with
`scripts/generate_sbom.sh`. The script uses `cargo-cyclonedx` 0.5.9; install it
with `cargo install cargo-cyclonedx --version 0.5.9 --locked`. GitHub Actions
uploads the BOM and the corresponding Linux CLI build as workflow artifacts.

On public repository pushes, GitHub Actions also creates a signed build
provenance attestation for that CLI and a separate attestation that associates
the SBOM with it. These attestations are attached to the workflow's repository
record and can be checked with `gh attestation verify`. Attestation generation
is skipped on pull requests and private repositories where the required GitHub
plan may not be available. These workflow attestations describe CI-produced
artifacts; they do not sign local developer builds or future release packages.
