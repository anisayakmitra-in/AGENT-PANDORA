"""Pre-boot migration history guard for restored cloud Hosts.

verifies that every applied migration checksum matches the expected manifest
before allowing a restored Host process to start.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def verify_migration_history(manifest_path: Path, migrations_dir: Path) -> tuple[bool, list[str]]:
    """Verify recorded migration checksums match files on disk.

    Returns `(ok, errors)`. Fails closed on missing files, digest mismatches,
    or malformed manifests.
    """
    errors: list[str] = []
    if not manifest_path.is_file():
        return False, [f"missing migration manifest: {manifest_path}"]
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        return False, [f"invalid migration manifest JSON: {exc}"]

    applied = manifest.get("applied")
    if not isinstance(applied, list):
        return False, ["manifest must contain an 'applied' list"]

    base = migrations_dir.resolve()
    for entry in applied:
        if not isinstance(entry, dict):
            errors.append("invalid migration entry (expected object)")
            continue
        name = entry.get("file")
        expected = entry.get("sha256")
        if not isinstance(name, str) or not isinstance(expected, str):
            errors.append("migration entry requires string 'file' and 'sha256'")
            continue
        target = (base / name).resolve()
        try:
            target.relative_to(base)
        except ValueError:
            errors.append(f"migration path escapes directory: {name}")
            continue
        if not target.is_file():
            errors.append(f"missing migration file: {name}")
            continue
        actual = sha256_file(target)
        if actual.lower() != expected.lower():
            errors.append(f"checksum mismatch for {name}: expected {expected}, got {actual}")

    return len(errors) == 0, errors


if __name__ == "__main__":
    import sys

    if len(sys.argv) != 3:
        print("usage: python migration_guard.py <manifest.json> <migrations_dir>")
        raise SystemExit(2)
    ok, errs = verify_migration_history(Path(sys.argv[1]), Path(sys.argv[2]))
    if ok:
        print("migration history verified")
        raise SystemExit(0)
    for err in errs:
        print(f"ERROR: {err}")
    raise SystemExit(1)
