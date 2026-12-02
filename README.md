<p align="center">
  <img src="assets/logo/cirnet-remote.png"
       alt="CIRNET Remote"
       width="480">
</p>

# CIRNET Remote

[English documentation](docs/en/index.md) · [Tài liệu tiếng Việt](docs/vi/index.md) · [Changelog](CHANGELOG.md)

Remote owns the Lab-First REST and WebSocket APIs, control authorization, assignments, projects, experiments, scheduling, leases and capture persistence. Its Rust service serves the Interface and connects to Hardware RPC 2.0 over a local endpoint. Remote selects the system candidate and its exact component inputs.

[System architecture](docs/en/architecture/system.md) · [Getting started](docs/en/guides/getting-started.md) · [Verification](docs/en/contributing/verification.md)

Rust domain code lives in `src/`. Maintained regression inputs live in
`tests/fixtures/`, with the reference runner in `tests/reference/`.
Deployment files are grouped by platform in `deployment/`.
