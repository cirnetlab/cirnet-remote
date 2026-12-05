# CIRNET Remote version 0 changelog

[Changelog index](README.md)

## Unreleased

- Validate incoming and persisted NCAP1 captures through typed Contracts metadata inspection.

- Use independently versioned CIRNET Database pools, transaction mechanics,
  locks and migration coordination. Remote keeps its existing schema, seven
  migrations and scheduler ownership. Auth, Projects and Assignments use
  typed Remote persistence adapters.

- Consolidate Remote fixtures by domain, restore frozen database inputs instead of running retired Python implementations, and run canonical graph regressions in component CI.
- Remove unused editor sample artwork and preserve the historical sources by revision and digest.
- Use canonical circuit references for Assignment 3.0 and preserve authorized assignment revisions during Virtual Digital execution.

### Added

- Serve canonical CircuitGraph 1.3 physical preview with the reviewed Contracts handoff and the existing Hardware simulation result.

- Serve the Virtual Digital HTTP profile when the selected Contracts resources include its verified handoff. Store CircuitGraph 1.3 in owner-scoped circuit revisions and create virtual experiments from an exact revision.

### Changed

- Let Windows candidate source selection stage an exact local Contracts production commit while the checkout stays on the Foundation activation commit.
- Use the frozen Foundation Contracts revision in component CI and package its relocated artifact allocator in native candidates.
- Standardize English major-version changelog navigation. Route system architecture references to CIRNET Rules.

### Fixed

- Pass an explicitly selected, digest-checked native model binding to the isolated Windows supervisor environment.

## v0.3.0-dev.1 — Development

This is the Windows x64 Native Candidate development line. The available Git tags and GitHub Releases provide no publication date for this version.

### Added

- Establish Remote Next ownership of the Windows native candidate.

### Changed

- Group HTTP decoding, diagnostic evidence and Linux deployment files by responsibility.
- Align repository references with the canonical CIRNET names.
- Migrate the Rust REST and WebSocket service into API, domain, application and infrastructure directories.
- Build against Contracts Next and keep the existing RPC and data compatibility.
- Preserve native deployment, migrations, capture persistence and scheduler safety regression tests.
- Adopt the Ecosystem, CIRNET Lab-First and FPGA target references and archive Lab-First v3.1.
- Run Windows component CI on master pushes with pinned private dependencies.
- Document the Actions secret permissions for component CI and manual candidates.
- Reproduce legacy compiler, HTTP and database fixtures from pinned Python references and run the ignored Rust regression tests.
- Exercise browser reconnect, NCAP parity, hard reload and native process cleanup in the installed candidate.
- Store verified corpora and database seeding sources in Remote Next and check native peers against the selected candidate manifest.
- Reused compatible candidates only after checking source provenance, toolchain identity, package digests and pinned E2E evidence. Kept native assembly output in the owned Remote session.

**Sources**

- [Version manifest](../../Cargo.toml)
- [Native implementation baseline](https://github.com/cirnetlab/cirnet-remote/commit/343247ec96cb5c85dae4e7e259511a745d634aec)
- [Latest source milestone recorded here](https://github.com/cirnetlab/cirnet-remote/commit/6ca8abf41f0c371abfebaf6319545f96c9a66c4c)
- [Earlier version index placeholder](https://github.com/cirnetlab/cirnet-remote/blob/f149ef68499b5687db6b7ac37147e06688446ae1/docs/changelogs/CHANGELOG_V0.md)
