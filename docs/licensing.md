# Licensing

## Ame UI

The Ame UI library is offered under either the MIT License or Apache License,
Version 2.0, as declared by `Cargo.toml`. The complete license texts are in
`LICENSE-MIT` and `LICENSE-APACHE`.

Programs and UI files authored with Ame, including `.ame` files, remain the
author's work. Ame does not assign them a license or require them to use the
library's license. Any third-party code, fonts, icons, images, or other assets
included in an application keep their own license and attribution requirements.

## Dependency review

`deny.toml` records the accepted licenses and the advisory, crate, and source
policies for the resolved Rust dependency graph. Run
`cargo deny check advisories bans licenses sources` to run the complete check.
The initial audit found 354 resolved packages across 14 SPDX
license identifiers. Three package expressions also offer a copyleft option
alongside an allowed permissive option (`r-efi` offers MIT/Apache or LGPL;
`self_cell` offers Apache or GPL). The allowlist accepts only the permissive
choices, and the check passes without allowing GPL or LGPL as standalone
licenses.

This Rust dependency check does not inventory every bundled font, image, icon,
or other non-Rust asset. It is also not a legal determination about a particular
product or distribution model.

Authors retain copyright in their `.ame` files and applications. They may keep
those files proprietary or distribute them under a license they choose; using
Ame does not require relicensing the author's UI definitions. This does not
change obligations for Ame itself, copied Ame code, or third-party assets and
libraries included in the application.

See [the shipped asset inventory](assets.md) for non-Rust assets used by the
repository and examples.
