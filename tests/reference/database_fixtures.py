"""Load frozen synthetic database inputs into an owned test session."""

from contextlib import closing
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys
from time import time
from urllib.parse import urlsplit
from zipfile import ZipFile


DIRECTORY = Path(__file__).resolve().parents[1] / "fixtures/database"
POSTGRES_MIGRATION_CASES = (
    *(f"r{rank:04d}" for rank in range(1, 8)),
    "unknown", "branched", "bad-legacy", "bad-index", "bad-payload",
)


def extract(kind, destination):
    provenance = json.loads((DIRECTORY / "provenance.json").read_bytes())
    entry = provenance["archives"][kind]
    archive = DIRECTORY / kind / "reference.zip"
    if hashlib.sha256(archive.read_bytes()).hexdigest() != entry["sha256"]:
        raise ValueError(f"Invalid {kind} fixture archive digest.")
    with ZipFile(archive) as source:
        if sorted(source.namelist()) != sorted(entry["members"]):
            raise ValueError(f"Unexpected {kind} fixture inventory.")
        for name, expected in entry["members"].items():
            relative = Path(name)
            if relative.anchor or ".." in relative.parts:
                raise ValueError(f"Invalid fixture member path: {name}")
            data = source.read(name)
            if hashlib.sha256(data).hexdigest() != expected:
                raise ValueError(f"Invalid digest for fixture member {name}.")
            target = destination / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as stream:
                stream.write(data)
    return provenance["captured_at_unix_seconds"]


def refresh_sessions(connection, captured_at, placeholder, schema=""):
    # Preserve the original lifetime and revocations. Never revive an already
    # expired historical session or adjust a fixture's lease timestamps.
    delta = time() - captured_at
    for table in ("auth_sessions", "lab_sessions"):
        connection.execute(
            f"UPDATE {schema}{table} SET expires_at = expires_at + {placeholder} "
            f"WHERE expires_at >= {placeholder}", (delta, captured_at)
        )


def prepare_sqlite(lane):
    captured_at = extract("sqlite", lane)
    for name in ("sessions/auth.sqlite", "sessions/projects.sqlite", "sessions/websocket.sqlite",
                 "assignments/assignment.sqlite", "stop/stop.sqlite"):
        with closing(sqlite3.connect(lane / name)) as connection:
            refresh_sessions(connection, captured_at, "?")
            connection.commit()


def postgres_fixture_url(url):
    target = urlsplit(url)
    if (target.scheme != "postgresql+psycopg" or target.hostname != "127.0.0.1" or
            not target.port or not target.path.startswith(("/cirnet_stage4_db_", "/cirnet_stage4_cutover_native_")) or
            target.query or target.fragment):
        raise ValueError("Expected a disposable loopback PostgreSQL fixture database.")
    return url.replace("postgresql+psycopg", "postgresql", 1)


def prepare_postgres(url, dump, captured_at, *, sessions=False):
    import psycopg

    # The caller has just created this database on the disposable loopback
    # server. Input SQL comes solely from the digest-checked fixture archive.
    with psycopg.connect(postgres_fixture_url(url), connect_timeout=5) as connection:
        connection.execute(dump.read_text(encoding="utf-8"), prepare=False)
        if sessions:
            refresh_sessions(connection, captured_at, "%s", schema="public.")


def prepare_postgres_migration(url, dump, snapshots, case):
    from psycopg import connect, sql

    if case not in POSTGRES_MIGRATION_CASES:
        raise ValueError("Unknown PostgreSQL migration fixture.")
    target = postgres_fixture_url(url)
    if not re.fullmatch(r"/cirnet_stage4_db_migration_history_[0-9a-f]{8}", urlsplit(target).path):
        raise ValueError("Expected an allocated PostgreSQL migration history database.")
    if case in {"unknown", "branched", "bad-legacy"}:
        with connect(target, connect_timeout=5) as pg:
            if case == "bad-legacy":
                pg.execute("CREATE TABLE lab_experiments (experiment_id varchar PRIMARY KEY)")
                pg.execute("INSERT INTO lab_experiments VALUES ('incomplete')")
            else:
                pg.execute("CREATE TABLE alembic_version (version_num varchar(32) PRIMARY KEY)")
                if case == "unknown":
                    pg.execute("INSERT INTO alembic_version VALUES ('unrecognized')")
                else:
                    pg.execute("INSERT INTO alembic_version VALUES ('0002_auth'), ('0003_projects')")
        return

    source = {"bad-index": "r0003", "bad-payload": "r0005"}.get(case, case)
    snapshot = snapshots / f"{source}.sqlite"
    # Frozen SQLite snapshots supply historical objects, markers, and rows.
    # Frozen PostgreSQL 18 DDL supplies dialect types, constraints and sequences.
    # Construct the starting state without calling the migration under test.
    with (closing(sqlite3.connect(snapshot.as_uri() + "?mode=ro", uri=True)) as sqlite,
          connect(target, connect_timeout=5) as pg):
        pg.execute(dump.read_text(encoding="utf-8"), prepare=False)
        pg.execute("SET search_path TO public")
        tables = [name for (name,) in sqlite.execute(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY rowid"
        )]
        indexes = {name for (name,) in sqlite.execute(
            "SELECT name FROM sqlite_schema WHERE type = 'index' AND sql IS NOT NULL"
        )}
        archived_tables = [name for (name,) in pg.execute(
            "SELECT tablename FROM pg_tables WHERE schemaname = 'public' ORDER BY tablename"
        )]
        archived = sql.SQL(", ").join(map(sql.Identifier, archived_tables))
        pg.execute(sql.SQL("TRUNCATE {} RESTART IDENTITY").format(archived))
        absent = [name for name in archived_tables if name not in tables]
        if absent:
            missing = sql.SQL(", ").join(map(sql.Identifier, absent))
            pg.execute(sql.SQL("DROP TABLE {}").format(missing))
        explicit_indexes = pg.execute(
            "SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid "
            "WHERE c.relnamespace = 'public'::regnamespace AND NOT i.indisunique"
        ).fetchall()
        for (name,) in explicit_indexes:
            if name not in indexes:
                pg.execute(sql.SQL("DROP INDEX {}").format(sql.Identifier(name)))
        for table in tables:
            columns = sqlite.execute("SELECT name, type FROM pragma_table_info(?)", (table,)).fetchall()
            placeholders = [sql.SQL("%s::json" if kind == "JSON" else "%s") for _, kind in columns]
            select = sql.SQL("SELECT * FROM {}").format(sql.Identifier(table)).as_string()
            insert = sql.SQL("INSERT INTO {} ({}) VALUES ({})").format(
                sql.Identifier(table), sql.SQL(", ").join(sql.Identifier(name) for name, _ in columns),
                sql.SQL(", ").join(placeholders))
            rows = [tuple(bool(value) if kind == "BOOLEAN" and value is not None else value
                          for (_, kind), value in zip(columns, row, strict=True))
                    for row in sqlite.execute(select)]
            with pg.cursor() as cursor:
                cursor.executemany(insert, rows)
            if any(name == "sequence" for name, _ in columns):
                sequence = pg.execute("SELECT pg_get_serial_sequence(%s, 'sequence')", (table,)).fetchone()[0]
                maximum = pg.execute(
                    sql.SQL("SELECT max(sequence) FROM {}").format(sql.Identifier(table))
                ).fetchone()[0]
                if maximum is not None:
                    pg.execute("SELECT setval(%s, %s)", (sequence, maximum))

        if "auth_audit" in tables:
            pg.execute("INSERT INTO auth_audit (occurred_at, actor_id, action, subject_id) "
                       "VALUES (1700000000, 'migration-guest', 'fixture-event', 'migration-project')")
        if "projects" in tables:
            pg.execute("INSERT INTO projects (project_id, owner_id, name, description, created_at, updated_at, revision, deleted) "
                       "VALUES ('migration-project', 'migration-guest', 'Fixture', '', 1, 2, 2, false)")
            pg.execute("INSERT INTO circuit_documents (document_id, project_id, owner_id, name, graph_schema_version, "
                       "created_at, updated_at, revision, deleted) VALUES ('migration-document', 'migration-project', "
                       "'migration-guest', 'Fixture', '1.3', 1, 2, 2, false)")
            pg.execute("INSERT INTO circuit_revisions VALUES ('migration-document', 2, 'Fixture', '1.3', "
                       "'{\"nodes\":[]}', 'migration-guest', 2)")
            pg.execute("INSERT INTO experiment_document_refs VALUES ('migration-sealed', 'migration-document', 2)")
        if case == "bad-index":
            pg.execute("DROP INDEX IF EXISTS ix_lab_experiments_owner_sequence")
            pg.execute("CREATE INDEX ix_lab_experiments_owner_sequence ON lab_experiments (sequence, owner_id)")
        if case == "bad-payload":
            pg.execute("UPDATE lab_experiments SET payload = '[]' WHERE experiment_id = 'migration-tombstone'")


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "migration-history":
        _, _, dump, snapshots, case = sys.argv
        prepare_postgres_migration(sys.stdin.read().strip(), Path(dump), Path(snapshots), case)
    else:
        _, dump, captured_at, sessions = sys.argv
        prepare_postgres(sys.stdin.read().strip(), Path(dump), int(captured_at), sessions=sessions == "true")
