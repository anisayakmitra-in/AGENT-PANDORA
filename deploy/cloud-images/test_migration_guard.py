from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import migration_guard  # noqa: E402


class MigrationGuardTests(unittest.TestCase):
    def test_verifies_valid_history(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            mig_dir = root / "migrations"
            mig_dir.mkdir()
            f1 = mig_dir / "001_init.sql"
            f1.write_text("CREATE TABLE t(id INT);\n", encoding="utf-8")
            manifest = root / "manifest.json"
            manifest.write_text(
                json.dumps(
                    {"applied": [{"file": "001_init.sql", "sha256": migration_guard.sha256_file(f1)}]}
                ),
                encoding="utf-8",
            )
            ok, errs = migration_guard.verify_migration_history(manifest, mig_dir)
            self.assertTrue(ok)
            self.assertEqual(errs, [])

    def test_rejects_mismatch_and_traversal(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            mig_dir = root / "migrations"
            mig_dir.mkdir()
            f1 = mig_dir / "001_init.sql"
            f1.write_text("CREATE TABLE t(id INT);\n", encoding="utf-8")
            manifest = root / "manifest.json"
            manifest.write_text(
                json.dumps(
                    {
                        "applied": [
                            {"file": "001_init.sql", "sha256": "0" * 64},
                            {"file": "../secret.sql", "sha256": "0" * 64},
                        ]
                    }
                ),
                encoding="utf-8",
            )
            ok, errs = migration_guard.verify_migration_history(manifest, mig_dir)
            self.assertFalse(ok)
            self.assertEqual(len(errs), 2)


if __name__ == "__main__":
    unittest.main()
