"""Match release assets to the builds from this exact workflow run."""
from hashlib import file_digest
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
from zipfile import ZipFile

CERTIFICATE = "2ef5676c733b7c1feee0c572fcc28ddb20c6c894b2f8d79165088cdcfad38d58"
APP = "com.kashumirkaiser.tauris.mobile"


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def checksum(file):
    with file.open("rb") as source:
        return file_digest(source, "sha256").hexdigest()


def version_code(version):
    require(re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", version, re.ASCII), "Invalid version")
    major, minor, patch = map(int, version.split("."))
    code = major * 1_000_000 + minor * 1000 + patch
    require(minor < 1000 and patch < 1000 and 0 < code <= 2_100_000_000, "Invalid Android version code")
    return str(code)


def check_sources(version):
    def read(path):
        return json.loads(Path(path).read_text(encoding="utf-8"))

    lock = read("package-lock.json")
    cargo = tomllib.loads(Path("src-tauri/Cargo.toml").read_text(encoding="utf-8"))
    packages = tomllib.loads(Path("src-tauri/Cargo.lock").read_text(encoding="utf-8"))["package"]
    versions = [
        read("package.json")["version"], lock["version"], lock["packages"][""]["version"],
        read("src-tauri/tauri.conf.json")["version"], cargo["package"]["version"],
        next(p["version"] for p in packages if p["name"] == "tauris")
    ]
    require(all(v == version for v in versions), "The desktop, Android and lockfile versions must agree")


def check_android(signed, built, version):
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools/36.0.0"
    certs = subprocess.check_output([tools / "apksigner", "verify", "--print-certs", signed], text=True)
    signers = re.findall(r"^Signer #\d+ certificate SHA-256 digest: ([a-f0-9]+)$", certs, re.M)
    require(signers == [CERTIFICATE], "APK must use the original Tauris signing key")
    details = subprocess.check_output([tools / "aapt2", "dump", "badging", signed], text=True)
    meta = dict(re.findall(r"(\w+)='([^']*)'", details.splitlines()[0]))
    require(meta.get("name") == APP and meta.get("versionName") == version
            and meta.get("versionCode") == version_code(version), "Unexpected APK package or version")

    # apksigner adds the APK signing block and may add JAR signature files.
    # Compare all other entries, including executable code and bundled assets.
    with ZipFile(signed) as apk, ZipFile(built) as original:
        names = set(apk.namelist())
        expected = set(original.namelist())
        require(len(names) == len(apk.namelist()) and len(expected) == len(original.namelist()),
                "Duplicate APK entry")
        require(expected <= names and names - expected <= {
            "META-INF/MANIFEST.MF", "META-INF/TAURIS.RSA", "META-INF/TAURIS.SF"
        }, "Unexpected APK files")
        for name in expected:
            require(apk.read(name) == original.read(name), f"APK differs from CI build in {name}")


def verify(folder, unsigned, version):
    check_sources(version)
    exe = folder / "Tauris-Setup-x64.exe"
    signed = folder / "Tauris-Mobile.apk"
    check_android(signed, unsigned, version)
    hashes = [f"{checksum(f)}  {f.name}\n" for f in (exe, signed)]
    require((folder / (exe.name + ".sha256")).read_text() == hashes[0],
            "Installer differs from the clean Windows installation test")
    for line, file in zip(hashes, [exe, signed]):
        (folder / (file.name + ".sha256")).write_text(line, encoding="ascii")
    (folder / "SHA256SUMS.txt").write_text("".join(hashes), encoding="ascii")
    print("Verified Windows installer, original Android signature and every APK entry.")


if __name__ == "__main__":
    verify(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3])
