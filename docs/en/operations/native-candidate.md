# Windows x64 native candidate

[Tiếng Việt](../../vi/operations/native-candidate.md)

Remote owns the release selection. The product candidate uses the
`0.3.0-dev.N` version line. The Database crate has its own version pinned in
Remote's `Cargo.toml`. Contracts governs protocol versions.
An assembled build is a development candidate. Record the verification scope
and manifest SHA-256 when accepting a candidate. Release publication is a
separate operation.

## Build from an exact source selection

Place `cirnet-remote`, `cirnet-contracts`, `cirnet-database`, `cirnet-simulator`,
`cirnet-hardware`, `cirnet-interface` and `cirnet-embedded-hardware` side by
side. Run PowerShell 7.4+ in the x64 MSVC developer environment. Install the
Rust toolchain specified in the repositories, Node.js 26.12.1, CMake and the
Windows SDK. Choose an existing absolute output parent outside every checkout.

From the Remote checkout, use a new selection file:

```powershell
$output = (Resolve-Path 'E:/cirnet-output').Path
$selection = Join-Path $output 'next-selection.json'
node scripts/native-source-selection.mjs lock $selection
./scripts/build-native-windows.ps1 -Selection $selection -OutputParent $output
```

The selection records the relative paths, sizes and SHA-256 digests of tracked
and non-ignored source files. Git revisions record the source context. Content
digests pin the exact bytes, including pending changes. Staging rejects changes
to the selection and copies only the selected sources into an owned session.
When the local Contracts checkout is on the Foundation activation commit,
append `--contracts-revision SHA` to the `lock` command and use the full
production revision recorded in the qualified Foundation selection. The local
commit must already exist. The tool inventories and stages that commit's tree
without moving the active checkout. Use clean, selected downstream checkouts
for qualification.
Hardware and Remote compile against the staged Contracts checkout. Remote
also compiles against the staged Database checkout. The
Interface SDK is generated against the newly built Remote's OpenAPI export.
The Embedded Hardware source archive records the selected Contracts FPGA schema.
Use `-Offline` when the locked Rust and npm dependencies are cached.

Select the approved Virtual Digital Contracts extension by its exact commit. The Interface native project helper combines the selected Contracts projection adapter with the pinned Project Manager and Format Core. The candidate manifest pins the helper executable.

The session's `assembly-result.json` gives the bundle directory, archive
and their digests. The manifest records each input tree, tool versions and the
size and SHA-256 of every packaged file. Keep the selection and reviewed
manifest digest with verification evidence. Different compiler environments
can yield different artifact bytes for the same selected sources.

## Launch for local development

Invoke the bundled launcher from PowerShell 7.4+ when orchestrating this
workflow. Use the same external `-DataDirectory`, `-Port` and
`-HardwarePort` for `Start` and `Stop`. Explicit `-InitializeDatabase`
initializes missing SQLite state. Start validates any existing database
without applying migrations or creating an administrator. For Vite, pass
`-DevPort` to `Start` to authorize only its exact `127.0.0.1` origin for
HTTP mutations and WebSocket connections. The three ports must be distinct.

For a read-only RPC readiness check, set `CIRNET_HARDWARE_GRPC_TARGET` to
the selected loopback endpoint and invoke `cirnet-remote.exe --check-hardware`.
It confirms an available virtual digital station without opening the database.

The build generates the standard native library and its station model bindings from the selected Contracts catalogs. `Start`, `Restart` and `Doctor` verify the packaged bindings against the manifest. To use a different reviewed binding file, supply its absolute path with `-NativeBindings` and lowercase SHA-256 with `-NativeBindingsSha256`.

Run `-Action Author -ProjectFile ABSOLUTE_PATH.cirproj` from the candidate root. The helper checks the packaged library against the manifest and prints a token for the Native project panel. Create the project and select **Initialize standard workspace** to register the library, schematic and assembly in one transaction.

## Verify the installed bundle

On a Windows development host, read the reviewed assembly receipt:

```powershell
$result = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
node scripts/verify-native-windows.mjs $result.directory $result.manifestSha256
node scripts/test-native-windows.mjs $result.directory $result.manifestSha256 $chromiumCache
```

`$chromiumCache` is the absolute directory containing the Chromium version
installed by the staged Interface's locked Playwright dependency. The test
installs into a fresh directory, checks artifact tamper rejection, runs the
Remote, Hardware and Simulator via the launcher, and exercises browser virtual
execution, event stream reconnect, Stop, persistence and snapshot restore.
The browser verifies the virtual AND capture's timestamps, values and SHA-256.
The smoke test checks that the stored, backed-up and restored capture bytes
match the browser payload and that the observed native processes exit after
Stop. Omitting the Chromium argument runs the installation and API checks with
reduced coverage.

Physical FPGA and ngspice remain **UNAVAILABLE** for this development
candidate. Production acceptance requires the applicable evidence for the
selected deployment host and the supported hardware and safety capabilities.

## Phase 02 qualification record — 2026-11-30

Phase 02 — Core System Integration is **COMPLETED & QUALIFIED** within the
Virtual Digital development candidate scope. Human acceptance was granted
on 2026-11-30. This is not production release approval or authorization to
remove legacy capabilities.

| Repository | Qualified source commit |
| --- | --- |
| Remote | `a09ce1bb295793f2f061545d0e67688adfd88635` |
| Interface | `3ca77dbf3b98b925089b036342380a00667509c9` |
| Hardware | `1b00b1b408bc2bd975123f1dbdd6d76271174e57` |
| Additive Contracts | `12b3c29d484730cfd75a1862e997588df424d90f` |
| Simulator | `526d516d36021da7cf68e753698ffe6854bb5a5c` |
| Embedded Hardware | `9133d9cc0e74fd04963ef8bd2ea3dde7500f8bf4` |

Foundation `1.0.0-candidate.2` remains qualified and unchanged: Format Core
`9da9a3fdf37ba757b34146d81cc7c1666ec8bf87`, Project Manager
`904c039d91e46b75c692a182a02f0cd4020817c4`, Contracts and Projection Adapter
`f4c51a718cf5b1185a38f20cbd55c9769f0cf110`, activation commit
`d2747a0267e0e9bfc7f8db5165171961f24e6ce5`. The additive Contracts input
does not replace the frozen Foundation.

| Evidence | Result |
| --- | --- |
| Local installed Windows candidate and retained Ubuntu x64 evidence | PASS — VD-01–VD-10 within the recorded scope |
| [Hosted Windows candidate, attempt 2](https://github.com/cirnetlab/cirnet-remote/actions/runs/46407277135/attempts/2) | PASS — assembly, installed verification, 118-file manifest and artifact upload |
| [Reviewed Interface candidate, attempt 2](https://github.com/cirnetlab/cirnet-interface/actions/runs/46420485946/attempts/2) | PASS — artifact/SDK/OpenAPI handoff, component checks, build and Chromium platform tests |
| Human acceptance | APPROVED — 2026-11-30 |

| Artifact identity | SHA-256 |
| --- | --- |
| Local Windows archive | `1cc5a44d633884b877f4bdff63cd100e2b107706560bf9f48ac532c1aa98a44e` |
| Local manifest | `b1b3038f3cd8a4fec99784fe3f5b74101f28018a4410716e8874496c320059e9` |
| Hosted Windows archive | `dee420c798cef84cd76b8619b1665c5b177515883fca9165990939acc921f38e` |
| Hosted manifest | `c604ead680514efaa961c8d7763f164aab683338c3b572b14f8a17ca388d4e22` |

The first hosted attempt failed at Embedded checkout (HTTP 403); the first
reviewed Interface attempt lacked the artifact-read secret. Both blockers
were resolved without changing the selected product sources. The successful
Interface attempt verified the hosted manifest digest above. Local and hosted
artifacts have distinct identities. Later documentation commits do not
replace the qualified source commits or artifact digests.

Phase 03 — Legacy Processing Consolidation may proceed within the approved
scope. Retain legacy main-workbench authoring and recovery, assignment
reference and publication semantics, mounted placement, memory editing,
powered/DC preview, historical readers and migration fixtures, independent
instrument contracts and capture compatibility until a verified replacement
or explicitly retained boundary exists. Native Virtual Digital supports the
qualified graphical edit and run path, not all legacy features. Preserve the
previous compatible candidate and matching project/database/capture backups
for rollback. Linux production deployment, physical execution and full
analog/SPICE remain outside this acceptance. The detailed report remains
in the separate system acceptance record.
