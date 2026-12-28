"""Fail when a desktop command, grant or transport has no explicit audit entry.

Read the dispatchers themselves. A comparison of the two tool catalogs alone
cannot detect a desktop feature missing from both. No app or network required.
"""

import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "src-tauri/src"
CLOUD = ROOT / "cloud/src"


def read(path):
    return path.read_text(encoding="utf-8")


def rust_function(file, name):
    """Select one rustfmt function through its matching indentation level."""
    source = read(NATIVE / file)
    found = re.search(
        rf"(?ms)^(?P<indent> *)[^\n]*?\bfn {name}\b.*?^(?P=indent)}}", source
    )
    if not found:
        raise AssertionError(f"Check dispatch in {file}, missing function {name}")
    return found.group()


def quoted(text):
    return set(re.findall(r'"([a-z][a-z0-9_]*)"', text))


def actions(source):
    """String-pattern arms, grouped recovery dispatch, and early returns."""
    names = set(re.findall(r'\baction(?:\.as_str\(\))?\s*==\s*"(\w+)"', source))
    for literals in re.findall(
        r'(?m)(?:^|[{,])\s*("[\w]+"(?:\s*\|\s*"[\w]+")*)\s*(?:if [^\n]*?)?=>', source
    ):
        names.update(quoted(literals))
    for patterns in re.findall(
        r"matches!\(\s*action(?:\.as_str\(\))?,([^)]*)\)", source
    ):
        names.update(quoted(patterns))
    return names


def native_actions():
    names = set()
    for file, function in [
        ("lib.rs", "call_scoped"),
        ("main.rs", "request"),
        ("phone/mod.rs", "command"),
        ("tunnel/supervisor.rs", "command"),
        ("recovery.rs", "emergency"),
        ("recovery.rs", "manage_history"),
        ("workspace.rs", "cloud_history"),
    ]:
        names.update(actions(rust_function(file, function)))
    return names


def native_list(file, name):
    assignment = re.search(rf"const {name}:[^=]*=\s*&\[(.*?)\];", read(NATIVE / file), re.S)
    if not assignment:
        raise AssertionError(f"Missing Rust list {name} in {file}")
    return quoted(assignment[1])


def ui_actions():
    """Recognize the literal, conditional and forwarded UI call forms in src/."""
    wrappers = {
        "App.svelte": "close",
        "PhoneAccess.svelte": "run",
        "IssuePanel.svelte": "write",
        "Connections.svelte": "write",
        "ChatGPT.svelte": "act",
    }
    names = set()
    for path in (ROOT / "src").rglob("*"):
        if path.suffix not in {".ts", ".svelte"} or ".test." in path.name:
            continue
        source = read(path)
        wrapper = wrappers.get(path.name)
        calls = "call" if not wrapper else f"call|{wrapper}"
        # Read only the first argument, including calls with nested TS generics.
        for match in re.finditer(
            rf"(?<![\w.])({calls})(?:<[^()]*?>)?\(\s*([^,)]+)", source
        ):
            fn, arg = match[1], match[2].strip()
            if arg.startswith("action:"):  # wrapper declaration
                continue
            if fn == "call" and wrapper and arg in {"action", "'chatgpt_' + action"}:
                continue
            prefix = "chatgpt_" if fn == "act" else ""
            if "?" in arg:
                arg = arg.split("?", 1)[1]
            for value in arg.split(":"):
                literal = re.fullmatch(r"""['"](\w+)['"]""", value.strip())
                if not literal:
                    raise AssertionError(f"Review dynamic call in {path.name}: {arg}")
                names.add(prefix + literal[1])
    return names


def catalog(suffix=""):
    items = json.loads(read(CLOUD / f"desktop-tools{suffix}.json"))
    tools = {item["name"]: item for item in items}
    if len(items) != len(tools):
        raise AssertionError("Duplicate tool in generated catalog")
    return tools


def audit_rows():
    """First three table fields are names, delivery and grant respectively."""
    result = {}
    document = read(ROOT / "docs/desktop-cloud-audit.md")
    for line in document.splitlines():
        if not line.startswith("| `"):
            continue
        labels, route, grant, reason = (s.strip() for s in line.strip("|").split("|"))
        for name in re.findall(r"`([^`]+)`", labels):
            if name in result or not reason:
                raise AssertionError(f"Duplicate or unexplained audit entry for {name}")
            result[name] = (route, grant)
    return result


def worker_list(name):
    block = re.search(
        rf"const {name} = new \w+\(\[(.*?)\]\)", read(CLOUD / "catalog.ts"), re.S
    )
    if not block:
        raise AssertionError(f"Missing Worker list {name}")
    # In queued the second element of each pair names the result ID field.
    pattern = r"\[\s*'(\w+)'" if name == "queued" else r"'(\w+)'"
    return set(re.findall(pattern, block[1]))


class DesktopCloudAudit(unittest.TestCase):
    maxDiff = None

    def test_native_dispatch_and_transports(self):
        entries = audit_rows()
        routes = {
            path
            for file in ("phone/server.rs", "bin/tauris-web.rs")
            for path in re.findall(r'\.route\(\s*"([^"]+)"', read(NATIVE / file))
        }
        routes.update(
            re.findall(r'request\.action == "(\w+)"', read(NATIVE / "cloud/live.rs"))
        )
        self.assertEqual(routes, {k for k, (r, _) in entries.items() if r == "Protocol"})
        self.assertEqual(native_actions(), set(entries) - routes - {"list_operations"})
        # A new IPC entry point must be included in the dispatcher audit.
        commands = re.findall(
            r"#\[tauri::command\]\s*(?:async )?fn (\w+)", read(NATIVE / "main.rs")
        )
        self.assertEqual(commands, ["request"])

    def test_frontend_actions(self):
        native, ui = native_actions(), ui_actions()
        self.assertEqual(ui - native, set())
        # Prevent silent loss of coverage if the UI renames its call wrapper.
        doc = read(ROOT / "docs/desktop-cloud-audit.md")
        self.assertIn(f"dispatches **{len(native)} distinct native commands**", doc)
        self.assertIn(f"UI calls {len(ui)} distinct names", doc)

    def test_cloud_grants(self):
        current, previous, entries = catalog(), catalog("-v4"), audit_rows()
        self.assertEqual(set(previous), native_list("lib.rs", "ASSISTANT"))
        self.assertEqual(set(current) - set(previous), native_list("workspace.rs", "EXTRA"))
        self.assertEqual(set(previous), {k for k, (_, g) in entries.items() if g == "Prior"})
        self.assertEqual(
            set(current) - set(previous),
            {k for k, (_, g) in entries.items() if g == "Expanded"},
        )
        self.assertEqual(
            set(current) | {"list_operations"},
            {k for k, (_, g) in entries.items() if g != "Local"},
        )
        self.assertEqual(entries["list_operations"], ("Cloud", "All"))
        self.assertIn("legacy.get('list_operations')!.tool", read(CLOUD / "mcp.ts"))

        # Some names stayed the same but gained arguments in the new grant.
        # A changed schema needs review even if the number of tools is stable.
        additions = {
            "create_deadline": {"document_id"},
            "read_project": {"link_offset"},
            "get_connections": {"limit", "offset"},
        }
        for name, old in previous.items():
            with self.subTest(name=name):
                schema = current[name]["inputSchema"]
                fields = schema.get("properties", {})
                for key in additions.get(name, set()):
                    self.assertIn(key, fields)
                    del fields[key]
                self.assertEqual(old["inputSchema"], schema)
                self.assertEqual(old["annotations"], current[name]["annotations"])

    def test_cloud_delivery(self):
        current, entries = catalog(), audit_rows()
        writes = {n for n, t in current.items() if not t["annotations"]["readOnlyHint"]}
        live = native_list("workspace.rs", "LIVE_WRITES") | {"import_source"}
        review = native_list("workspace.rs", "REVIEW") | {
            "save_document", "save_sheet", "propose_document_edit", "propose_sheet_edit"
        }
        self.assertEqual(
            set(current) - writes, (native_list("lib.rs", "READ") & set(current)) - live
        )
        self.assertEqual(worker_list("queued"), writes - live)
        self.assertEqual(worker_list("liveWrites"), live)
        self.assertEqual(worker_list("localReview"), review)

        block = re.search(r"const offline:.*?= \{(.*?)\n}", read(CLOUD / "catalog.ts"), re.S)
        snapshots = set(re.findall(r"^  (\w+):", block[1], re.M))
        for route, expected in [
            ("Live write", live),
            ("Queue", writes - live - review),
            ("Review", review),
            ("Live", set(current) - writes - snapshots),
            ("Snapshot", snapshots),
        ]:
            with self.subTest(route=route):
                self.assertEqual({k for k, (r, _) in entries.items() if r == route}, expected)


if __name__ == "__main__":
    unittest.main()
