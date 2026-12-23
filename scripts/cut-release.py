"""Sign the next Tauris APK locally and start a versioned release on GitHub."""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

REPO = "Kashumir-Kaiser/Tauris"
CERT = "2ef5676c733b7c1feee0c572fcc28ddb20c6c894b2f8d79165088cdcfad38d58"
APK = "release/Tauris-Mobile.apk"
COMMIT = """
mutation Release($input: CreateCommitOnBranchInput!) {
  createCommitOnBranch(input: $input) { commit { oid url } }
}
"""


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def run(*args, data=None, cwd=None):
    return subprocess.run(args, cwd=cwd, input=data, check=True, stdout=subprocess.PIPE).stdout


def api(path, payload=None):
    args = ["gh", "api", "--hostname", "github.com", path]
    if payload is None:
        return json.loads(run(*args))
    return json.loads(run(*args, "--method", "POST", "--input", "-", data=json.dumps(payload).encode()))


def version_code(version):
    require(re.fullmatch(r"(0|[1-9][0-9]{0,3})(?:\.(0|[1-9][0-9]{0,2})){2}", version),
            "Use x.y.z with no leading zeros and minor and patch versions below 1000.")
    major, minor, patch = map(int, version.split("."))
    code = major * 1_000_000 + minor * 1000 + patch
    require(0 < code <= 2_100_000_000, "Version exceeds Android's versionCode range.")
    return code


def bump(root, version):
    """Preserve existing formatting and verify only Tauris version fields change."""
    old = json.loads((root / "package.json").read_bytes())["version"]
    require(version_code(version) > version_code(old), f"Choose a version higher than {old}.")
    changes = []
    for path in ("package.json", "package-lock.json", "src-tauri/tauri.conf.json",
                 "src-tauri/Cargo.toml", "src-tauri/Cargo.lock"):
        file = root / path
        source = file.read_text(encoding="utf-8")
        is_json = path.endswith(".json")
        parse = json.loads if is_json else tomllib.loads
        expected = parse(source)
        if is_json:
            fields = [expected]
            if path == "package-lock.json":
                fields.append(expected["packages"][""])
            prefix = '"version": "'
        else:
            packages = expected["package"]
            fields = [packages] if isinstance(packages, dict) else [p for p in packages if p["name"] == "tauris"]
            prefix = 'name = "tauris"\nversion = "'
        require(fields and all(f["version"] == old for f in fields), f"Inconsistent version in {path}")
        for field in fields:
            field["version"] = version
        updated = source.replace(prefix + old + '"', prefix + version + '"', len(fields))
        require(parse(updated) == expected, f"Unexpected format in {path}")
        content = updated.encode()
        file.write_bytes(content)
        changes.append({"path": path, "contents": base64.b64encode(content).decode()})
    return changes


def build(root, version):
    require(os.environ.get("ANDROID_HOME"), "Set ANDROID_HOME to the Android SDK.")
    env = os.environ.copy()
    for token in ("GH_TOKEN", "GITHUB_TOKEN"):
        env.pop(token, None)
    subprocess.run(["bash", "./tauris.sh", "build", "android"], cwd=root, env=env, check=True)
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools" / "36.0.0"
    signer = tools / ("apksigner.bat" if os.name == "nt" else "apksigner")
    info = run(signer, "verify", "--print-certs", APK, cwd=root).decode()
    pins = re.findall(r"^Signer #\d+ certificate SHA-256 digest: ([0-9a-fA-F]+)", info, re.M)
    require([p.lower() for p in pins] == [CERT], "APK is not signed by the Tauris release key.")
    package = run(tools / "aapt2", "dump", "badging", APK, cwd=root).decode().splitlines()[0]
    require(package.startswith("package: name='com.kashumirkaiser.tauris.mobile' "
                               f"versionCode='{version_code(version)}' versionName='{version}'"),
            "Unexpected APK package or version.")
    return (root / APK).read_bytes()


def release(version, dry_run):
    version_code(version)
    require(run("git", "branch", "--show-current").strip() == b"main", "Switch to main first.")
    require(not run("git", "status", "--porcelain", "--untracked-files=no"), "Commit tracked changes first.")
    head = run("git", "rev-parse", "HEAD").decode().strip()
    require(head == api(f"repos/{REPO}/git/ref/heads/main")["object"]["sha"],
            "Update to the latest GitHub main before releasing.")
    with tempfile.TemporaryDirectory(prefix="tauris-release-") as folder:
        root = Path(folder)
        run("tar", "-xf", "-", cwd=root, data=run("git", "archive", "--format=tar", head))
        changes = bump(root, version)
        apk = build(root, version)
    oid = run("git", "hash-object", "--stdin", data=apk).decode().strip()
    require(re.fullmatch("[0-9a-f]{40}", oid), "Expected a Git SHA-1 object ID.")
    if dry_run:
        print(f"Verified Tauris {version} ({oid}). No changes sent to GitHub.")
        return
    blob = api(f"repos/{REPO}/git/blobs", {"content": base64.b64encode(apk).decode(), "encoding": "base64"})
    require(blob["sha"] == oid, "APK upload did not match the signed file.")
    commit = {
        "branch": {"repositoryNameWithOwner": REPO, "branchName": "main"},
        "expectedHeadOid": head,
        "message": {"headline": f"Release Tauris {version}", "body": f"Tauris-APK: {oid}"},
        "fileChanges": {"additions": changes},
    }
    result = api("graphql", {"query": COMMIT, "variables": {"input": commit}})
    print("Release submitted:", result["data"]["createCommitOnBranch"]["commit"]["url"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("--dry-run", action="store_true", help="Build and verify without uploading.")
    args = parser.parse_args()
    os.chdir(Path(__file__).resolve().parents[1])
    try:
        release(args.version, args.dry_run)
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
