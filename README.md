# Tauris

Tauris is a Tauri 2 desktop starter. The HTML form in `src/` invokes the Rust
`greet` command in `src-tauri/src/main.rs`. A blank name defaults to Tauris.

## Local development

Install [Tauri's platform prerequisites](https://v2.tauri.app/start/prerequisites/),
stable Rust, and Node.js with npm. From the repository root, run

```sh
npm ci
npm run tauri -- dev
```

Enter Ada and press Return. The window should show “Hello, Ada!” and
“Rust connected”. The Tauri CLI serves the static frontend during development.

## Checks and debug build

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run tauri -- build --debug --no-bundle -- --locked
```

## Tauris cloud environment

Run `source /workspace/tauris-tools/env.sh` in each new shell before the
checks above. The cloud image stores Rust and the Linux SDK under `/workspace`.
WebKit needs its helper programs at a fixed path, so launch the app through
the workspace wrapper on the cloud desktop.

```sh
cd /workspace/Tauris
/workspace/tauris-tools/with-sdk npm run tauri -- dev
```

For a headless check after the debug build, run

```sh
source /workspace/tauris-tools/env.sh
xvfb-run -a dbus-run-session -- /workspace/tauris-tools/with-sdk /workspace/tauris-tools/smoke
```
