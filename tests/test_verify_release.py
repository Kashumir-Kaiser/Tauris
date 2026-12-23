"""Offline checks of the installer verification job with synthetic artifacts."""
import importlib.util
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

spec = importlib.util.spec_from_file_location(
    "verify_release", Path(__file__).resolve().parents[1] / "scripts/verify-release.py"
)
verify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verify)


class VerifyRelease(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.signed = self.root / "Tauris-Mobile.apk"
        self.built = self.root / "unsigned.apk"
        self.exe = self.root / "Tauris-Setup-x64.exe"
        self.exe.write_bytes(b"tested installer")
        self.sidecar = self.root / (self.exe.name + ".sha256")
        self.sidecar.write_bytes(f"{verify.checksum(self.exe)}  {self.exe.name}\r\n".encode())
        for path in (self.built, self.signed):
            with ZipFile(path, "w") as apk:
                apk.writestr("classes.dex", b"release")
                if path == self.signed:
                    apk.writestr("META-INF/TAURIS.RSA", b"test signature")

    def check(self):
        results = [
            f"Signer #1 certificate SHA-256 digest: {verify.CERTIFICATE}\n",
            f"package: name='{verify.APP}' versionCode='1001000' versionName='1.1.0'\n",
        ]
        with patch.dict(verify.os.environ, ANDROID_HOME="sdk"), \
                patch.object(verify.subprocess, "check_output", side_effect=results), \
                patch.object(verify, "check_sources"):
            verify.verify(self.root, self.built, "1.1.0")

    def test_converts_windows_checksums_and_includes_both_installers(self):
        self.check()
        expected = "".join(f"{verify.checksum(p)}  {p.name}\n" for p in (self.exe, self.signed))
        self.assertEqual((self.root / "SHA256SUMS.txt").read_text(), expected)

    def test_installer_must_match_successful_windows_test(self):
        self.exe.write_bytes(b"unverified")
        with self.assertRaisesRegex(SystemExit, "Installer differs"):
            self.check()

    def test_no_extra_files(self):
        with ZipFile(self.signed, "a") as apk:
            apk.writestr("assets/other.js", b"unexpected")
        with self.assertRaisesRegex(SystemExit, "Unexpected APK files"):
            self.check()

    def test_matching_filenames_are_insufficient(self):
        with ZipFile(self.built, "w") as apk:
            apk.writestr("classes.dex", b"different")
        with self.assertRaisesRegex(SystemExit, "APK differs"):
            self.check()


if __name__ == "__main__":
    unittest.main()
