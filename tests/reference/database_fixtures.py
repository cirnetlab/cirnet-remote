"""Load frozen synthetic database inputs into an owned test session."""

from contextlib import closing
import hashlib
import json
from pathlib import Path
import sqlite3
import sys
from time import time
from urllib.parse import urlsplit
from zipfile import ZipFile


DIRECTORY = Path(__file__).resolve().parents[1] / "fixtures/database"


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


def prepare_postgres(url, dump, captured_at, *, sessions=False):
    import psycopg

    target = urlsplit(url)
    if (target.scheme != "postgresql+psycopg" or target.hostname != "127.0.0.1" or
            not target.port or not target.path.startswith(("/cirnet_stage4_db_", "/cirnet_stage4_cutover_native_")) or
            target.query or target.fragment):
        raise ValueError("Expected a disposable loopback PostgreSQL fixture database.")
    # The caller has just created this database on the disposable loopback
    # server. Input SQL comes solely from the digest-checked fixture archive.
    with psycopg.connect(url.replace("postgresql+psycopg", "postgresql", 1), connect_timeout=5) as connection:
        connection.execute(dump.read_text(encoding="utf-8"), prepare=False)
        if sessions:
            refresh_sessions(connection, captured_at, "%s", schema="public.")


if __name__ == "__main__":
    _, dump, captured_at, sessions = sys.argv
    prepare_postgres(sys.stdin.read().strip(), Path(dump), int(captured_at), sessions=sessions == "true")
