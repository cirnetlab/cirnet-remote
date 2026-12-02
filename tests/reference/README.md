# Remote regression inputs

The runner verifies the [JSON corpus digests](../fixtures/corpus/provenance.json)
and the [database archive and member digests](../fixtures/database/provenance.json)
before starting Remote tests. The compiler, topology, HTTP and station
expectations come from recorded reference outputs.

The archives were captured from the
[historical Python seeders](https://github.com/cirnetlab/cirnet-remote/tree/4493ed9196230db36f0406ea33d80c6e12d4b9ed/tests/reference)
using a fresh SQLite fixture root and an isolated PostgreSQL 18.6 cluster.
The Rust migrations under test did not produce the input databases or the
expected outcomes. The SQLite archive covers the unversioned schema, revisions
0001–0007, unknown and branched revisions, invalid schema and index shapes,
duplicate records and unsafe journal sidecars. PostgreSQL retains the legacy
migration, duplicate collision and isolated runtime, auth and authority inputs.
The Rust test assertions remain the verification of the migrated results.

The loader restores each case to a fresh external session. It advances only
the expiry values of sessions that were live at capture time. Revocation,
ownership, lease timestamps and historical database rows stay as recorded.
This synthetic data includes test-only actor IDs and tokens. Absolute paths
and PostgreSQL connection strings are supplied only at runtime. PostgreSQL SQL
dumps omit client-only psql guards and the version-specific
`transaction_timeout` setting. The compact archives are fixture inputs rather
than product databases.

The previous Git revision also retains the
[removed editor samples](https://github.com/cirnetlab/cirnet-remote/tree/4493ed9196230db36f0406ea33d80c6e12d4b9ed/assets).
The inventory digests in the database provenance file hash each sorted UTF-8
Git path, a NUL, its lowercase blob SHA-256 and a newline. The Remote fixture
inputs are distributed under [GPL-3.0](../../LICENSE).

The remaining Python RPC peer generates its bindings from the selected
Contracts schema. The optional native-peer lane verifies the selected
Hardware and worker binaries and their runtime contract resources. Its
mounted-resistor preview uses the original catalog identity in the archived
assignment graph. The test model bindings include that exact fixture identity.
[Running verification](../../docs/en/contributing/verification.md)
