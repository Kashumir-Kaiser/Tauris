"""Build the Windows Cloud setup bundle from a pinned Windows CI archive."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED, ZIP_STORED

ROOT = Path(__file__).resolve().parents[1]
EXE = "Tauris-Setup-x64.exe"
FILES = (
    "Setup Tauris Cloud.cmd", "Get Tauris Code.cmd", "LICENSE", "package.json",
    "docs/cloud.md", "docs/desktop-cloud-audit.md",
    "scripts/cloud-bootstrap.ps1", "scripts/cloud-connect.ps1", "scripts/cloud-desktop.ps1",
    "scripts/cloud-hash.ps1", "scripts/cloud-state.ps1", "scripts/setup-cloud.mjs", "scripts/cloud-installer.json",
    "cloud/package.json", "cloud/package-lock.json", "cloud/wrangler.example.jsonc",
    "cloud/src/desktop-tools.json", "cloud/src/desktop-tools-v4.json", "cloud/src/auth.ts", "cloud/src/catalog.ts",
    "cloud/src/index.ts", "cloud/src/mcp.ts", "cloud/src/relay.ts", "cloud/src/sync.ts",
    "cloud/migrations/0001_cloud.sql", "cloud/migrations/0002_pairing.sql",
    "cloud/migrations/0003_workspace_tools.sql", "cloud/migrations/0004_entity_search.sql",
)


def package(archive, target):
    pin = json.loads((ROOT / "scripts/cloud-installer.json").read_bytes())
    if pin["version"] != json.loads((ROOT / "package.json").read_bytes())["version"]:
        raise ValueError("Mismatched Windows version")
    if sha256(archive.read_bytes()).hexdigest() != pin["archiveSha256"]:
        raise ValueError("Archive differs from the pinned GitHub Actions artifact")
    with ZipFile(archive) as source:
        binary = source.read(EXE)
        checksum = source.read(EXE + ".sha256").decode("ascii").split()
        if not binary.startswith(b"MZ") or checksum != [pin["exeSha256"], EXE] or (
                sha256(binary).hexdigest() != pin["exeSha256"]):
            raise ValueError("Unexpected installer or checksum")
    # Never copy ignored Wrangler profiles, local state, env files, or a developer's workspace.
    with ZipFile(target, "x", compression=ZIP_DEFLATED) as bundle:
        for name in FILES:
            data = (ROOT / name).read_bytes()
            if name.endswith(".cmd"):
                data = data.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
            bundle.writestr(name, data)
        bundle.writestr("release/" + EXE, binary, compress_type=ZIP_STORED)
        bundle.writestr("release/" + EXE + ".sha256", f"{pin['exeSha256']}  {EXE}\r\n")
    with ZipFile(target) as check:
        if check.testzip() or sha256(check.read("release/" + EXE)).hexdigest() != pin["exeSha256"]:
            raise ValueError("Bundle failed verification")
    print(sha256(target.read_bytes()).hexdigest(), target.name)


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, help="Tauris-Setup-x64.zip from Windows installer CI")
    parser.add_argument("target", type=Path, nargs="?", default=Path("Tauris-Cloud-" + json.loads((ROOT / "package.json").read_bytes())["version"] + "-Windows-x64.zip"))
    args = parser.parse_args()
    package(args.archive, args.target)
