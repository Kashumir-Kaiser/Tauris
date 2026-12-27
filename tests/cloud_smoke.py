"""Linux loopback smoke test. Uses local D1/KV, disposable keys and a real tauris-web process."""
import base64
from contextlib import contextmanager
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import signal
import socket
import ssl
import subprocess
import tempfile
import time
from urllib.parse import parse_qs, urlencode, urlsplit
import uuid

from mcp_smoke import BIN, ui

ROOT = Path(__file__).resolve().parents[1]
WRANGLER = str(ROOT / "cloud/node_modules/.bin/wrangler")
OWNER, TOKEN = secrets.token_hex(32), secrets.token_hex(32)


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextmanager
def server(command, env, port):
    with subprocess.Popen(command, env=env, start_new_session=True) as proc:
        try:
            for _ in range(300):
                assert proc.poll() is None, "Server failed to start"
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=1):
                        break
                except ConnectionRefusedError:
                    time.sleep(.1)
            else:
                raise TimeoutError("Server did not start")
            yield
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)


def connect(port, cert):
    origin = f"https://127.0.0.1:{port}"
    resource = origin + "/mcp"
    redirect = "https://chatgpt.com/connector_platform_oauth_redirect"
    context = ssl.create_default_context(cafile=cert)

    def request(path, payload=None, form=None, **headers):
        connection = http.client.HTTPSConnection("127.0.0.1", port, context=context, timeout=10)
        try:
            data = None
            if payload:
                data = json.dumps(payload)
                headers["Content-Type"] = "application/json"
            if form:
                data = urlencode(form)
                headers["Content-Type"] = "application/x-www-form-urlencoded"
            connection.request("POST" if data else "GET", path, data, headers)
            response = connection.getresponse()
            raw = response.read().decode()
            assert response.status in (200, 201, 303), (path.split("?")[0], response.status, raw[:300])
            return raw, response.headers
        finally:
            connection.close()

    registration, _ = request("/register", dict(
        client_name="Smoke", redirect_uris=[redirect], response_types=["code"],
        grant_types=["authorization_code", "refresh_token"], token_endpoint_auth_method="none"))
    client = json.loads(registration)["client_id"]
    verifier = secrets.token_hex(32)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    page, headers = request("/authorize?" + urlencode(dict(
        client_id=client, state="smoke", resource=resource, scope="tauris offline_access",
        response_type="code", redirect_uri=redirect, code_challenge_method="S256", code_challenge=challenge)))
    handle = re.search('name="handle" value="([^"]+)"', page)[1]
    _, approval = request("/authorize", form=dict(secret=OWNER, handle=handle, decision="allow"),
                          Origin=origin, Cookie=headers["Set-Cookie"].split(";")[0])
    # Capture the callback locally. No request goes to ChatGPT.
    code = parse_qs(urlsplit(approval["Location"]).query)["code"][0]
    reply, _ = request("/token", form=dict(grant_type="authorization_code", client_id=client,
                       code_verifier=verifier, redirect_uri=redirect, resource=resource, code=code))
    token = json.loads(reply)["access_token"]

    def call(name, **args):
        raw, _ = request("/mcp", dict(jsonrpc="2.0", id=1, method="tools/call",
                         params=dict(name=name, arguments=args)), Authorization="Bearer " + token,
                         Accept="application/json, text/event-stream")
        result = json.loads(raw)["result"]
        assert not result.get("isError"), result
        assert "NEVER_SYNC" not in raw
        return json.loads(result["content"][0]["text"])["result"]
    return call


def exercise(directory, port, cert):
    call = connect(port, cert)
    local = free_port()
    data = directory / "workspace"
    env = dict(os.environ, TAURIS_DATA_DIR=str(data), TAURIS_CLOUD_WORKSPACE=str(data),
               TAURIS_CLOUD_URL=f"https://127.0.0.1:{port}", TAURIS_CLOUD_TOKEN=TOKEN,
               TAURIS_PORT=str(local), TAURIS_BACKUP_DIR="", TAURIS_DIST=str(ROOT / "dist"),
               SSL_CERT_FILE=str(cert))
    cmd = [str(BIN / "tauris-web")]
    with server(cmd, env, local):
        item = ui(local, "create_deadline", title="Local", description="NEVER_SYNC",
                  due_local="2099-04-01", timezone="Asia/Ho_Chi_Minh")
        ui(local, "set_preferences", cloud_sync=True)
        assert not ui(local, "get_settings")["assistant"]
        assert not (data / "bridge.json").exists()
        for _ in range(100):
            cloud = ui(local, "get_settings")["cloud_status"]
            assert not cloud["error"], cloud
            if cloud["last_sync"]:
                break
            time.sleep(.15)
        assert cloud["last_sync"], cloud
        assert call("get_deadline", id=item["id"])["sync_status"] == "synced"

    # The desktop is completely stopped during these MCP calls.
    deadline = call("get_deadline", id=item["id"])
    for name, args in [
        ("create_deadline", dict(title="Remote", due_local="2099-05-01T10:00",
                                 timezone="Asia/Ho_Chi_Minh", reminders=[dict(before_minutes=90)])),
        ("create_sheet", dict(title="Budget", deadline_id=item["id"])),
        ("propose_document_edit", dict(document_id=item["id"], revision=deadline["document_revision"],
                                       text="For local review")),
        ("update_deadline", dict(id=item["id"], revision=deadline["revision"], status="completed"))
    ]:
        op = str(uuid.uuid4())
        for _ in range(2):
            receipt = call(name, operation_id=op, **args)
            assert receipt["status"] == "pending"
            if name == "create_deadline":
                alias = receipt["deadline_id"]
                pending = call("get_deadline", id=alias)
                assert pending["sync_status"] == "pending" and pending["title"] == "Remote"
    assert len(call("list_operations")["items"]) == 4
    assert [d["id"] for d in call("list_deadlines", status="open")["items"]] == [alias]
    finished = call("get_deadline", id=item["id"])
    assert finished["status"] == "completed" and finished["sync_status"] == "pending"
    with server(cmd, env, local):
        for _ in range(60):
            receipts = call("list_operations")["items"]
            if all(row["status"] == "applied" for row in receipts):
                break
            time.sleep(.25)
        else:
            raise AssertionError((receipts, ui(local, "get_settings")["cloud_status"]))
        assert len(call("list_deadlines")["items"]) == 2
        synced = call("get_deadline", id=alias)
        assert synced["sync_status"] == "synced" and synced["id"] != alias
        assert not (data / "bridge.json").exists()
        assert not ui(local, "get_settings")["assistant"]
        saved = ui(local, "get_deadline", id=item["id"])
        assert saved["description"] == "NEVER_SYNC" and saved["status"] == "completed"
        entries = ui(local, "list_deadlines", status="all")
        assert len(entries) == 2
        assert next(d for d in entries if d["title"] == "Remote")["reminders"] == [{"before_minutes": 90}]
        suggestions = ui(local, "list_suggestions", document_id=item["id"])
        assert len(suggestions) == 1 and suggestions[0]["text"] == "For local review"
        assert suggestions[0]["status"] == "pending"
        sheet_id = next(row["result_id"] for row in receipts if row["action"] == "create_sheet")
        sheet = ui(local, "read_sheet", id=sheet_id)
        assert sheet["title"] == "Budget" and not sheet["cells"]
        # Same HTTPS endpoint and OAuth token for a write with the desktop online.
        op = str(uuid.uuid4())
        call("update_deadline", operation_id=op, id=synced["id"],
             revision=synced["revision"], status="completed")
        for _ in range(48):
            if call("list_operations", operation_id=op)["items"][0]["status"] == "applied":
                break
            time.sleep(1)
        else:
            raise AssertionError("Online update never reached Tauris")
        assert ui(local, "get_deadline", id=synced["id"])["status"] == "completed"
        assert not (data / "bridge.json").exists()
    assert len(call("list_deadlines", status="completed")["items"]) == 2
    print("Cloud smoke passed with local MCP off: OAuth, offline and online writes, restart, privacy and receipts.")


def main(directory):
    os.chdir(ROOT / "cloud")
    key, cert = directory / "key.pem", directory / "cert.pem"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key,
                    "-out", cert, "-days", "1", "-subj", "/CN=localhost",
                    "-addext", "subjectAltName=IP:127.0.0.1"], check=True, stderr=subprocess.DEVNULL)
    port = free_port()
    env = dict(os.environ, WRANGLER_SEND_METRICS="false", CI="true")
    flags = ["--config", "wrangler.example.jsonc", "--local", "--persist-to", str(directory / "state")]
    subprocess.run([WRANGLER, "d1", "migrations", "apply", "DB", *flags], check=True, env=env)
    with server([WRANGLER, "dev", *flags, "--port", str(port), "--ip", "127.0.0.1",
                 "--local-protocol", "https", "--https-key-path", key, "--https-cert-path", cert,
                 "--var", "OWNER_SECRET:" + OWNER, "--var", "SYNC_SECRET:" + TOKEN], env, port):
        exercise(directory, port, cert)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        main(Path(tmp))
