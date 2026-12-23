"""Offline release tests with fake GitHub and signing responses."""
import base64
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("cut_release", Path(__file__).resolve().parents[1] / "scripts/cut-release.py")
cut = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cut)


class CutRelease(unittest.TestCase):
    def test_version_boundaries(self):
        self.assertEqual(cut.version_code("1.1.0"), 1_001_000)
        for bad in ("1.2", "1.01.0", "1.2.3-dev", "1.1000.0", "1.0.1000", "2100.0.1"):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                cut.version_code(bad)

    def test_changes_are_limited_to_versions(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "src-tauri").mkdir()
            for path in ("package.json", "package-lock.json", "src-tauri/tauri.conf.json"):
                (root / path).write_text('{"version": "1.2.3", "packages":{"":{"version": "1.2.3"}}}')
            for name, section in (("Cargo.toml", "[package]"), ("Cargo.lock", "[[package]]")):
                (root / "src-tauri" / name).write_text(section + '\nname = "tauris"\nversion = "1.2.3"\n')
            for version in ("1.2.2", "1.2.3"):
                with self.assertRaises(SystemExit):
                    cut.bump(root, version)
            self.assertEqual(len(cut.bump(root, "1.2.4")), 5)
            self.assertEqual(json.loads((root / "package-lock.json").read_text())["packages"][""]["version"], "1.2.4")
            self.assertEqual(json.loads((root / "package.json").read_text())["packages"][""]["version"], "1.2.3")

    def test_wrong_certificate(self):
        with patch.dict(cut.os.environ, ANDROID_HOME="sdk"), patch.object(cut.subprocess, "run"), \
                patch.object(cut, "run", return_value=b"Signer #1 certificate SHA-256 digest: deadbeef"):
            with self.assertRaisesRegex(SystemExit, "release key"):
                cut.build(Path("."), "1.2.4")

    def test_dry_run_upload_and_commit_lease(self):
        head, oid = "a" * 40, "b" * 40
        def command(*args, **kwargs):
            return {"branch": b"main", "status": b"", "rev-parse": head.encode(),
                    "archive": b"", "-xf": b"", "hash-object": oid.encode()}[args[1]]
        ref = {"object": {"sha": head}}
        result = {"data": {"createCommitOnBranch": {"commit": {"url": "test"}}}}
        with patch.object(cut, "run", command), patch.object(cut, "build", return_value=b"signed"), \
                patch.object(cut, "bump", return_value=[]), patch.object(cut, "api") as api:
            api.side_effect = [ref, ref, {"sha": oid}, result]
            cut.release("1.2.4", True)
            self.assertEqual(api.call_count, 1)
            cut.release("1.2.4", False)
            upload = api.call_args_list[2].args[1]
            self.assertEqual(base64.b64decode(upload["content"]), b"signed")
            changes = api.call_args.args[1]["variables"]["input"]
            self.assertEqual(changes["expectedHeadOid"], head)
            self.assertEqual(changes["message"], {"headline": "Release Tauris 1.2.4", "body": f"Tauris-APK: {oid}"})
            api.side_effect = [ref, {"sha": head}]
            with self.assertRaisesRegex(SystemExit, "upload"):
                cut.release("1.2.4", False)
            self.assertEqual(api.call_count, 6)


if __name__ == "__main__":
    unittest.main()
