#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

usage() {
  cat <<'HELP'
Usage: ./tauris.sh [command] [target]

  start          Start the local web server (default). Stop with Ctrl+C.
  start desktop  Run the desktop app with live reload.
  build          Build the optimized browser app and MCP adapter.
  build desktop  Package the app for this computer.
  build android  Build and sign the standalone Android reader.
  build mcp      Build just the MCP adapter.
  release X.Y.Z  Sign locally and submit both installers for a tested GitHub release.
  audit          Run the complete local audit and write reports/audit/index.html.
  audit --offline  Use cached packages and advisory results without network access.
  test           Run portable checks, unit tests, MCP and browser tests.
  test quick     Run type checks and unit tests without a browser.
  test mcp       Test the MCP adapter against a temporary workspace.
  test browser   Run browser tests in headless Chromium.
  test desktop   Run desktop Rust checks and tests.
  test android   Test the reader and sync host and compile Android tests.
  test native    Build and smoke-test the Linux desktop under Xvfb.
  test perf      Benchmark the local workspace.

Node dependencies are installed when needed. See README.md for prerequisites.
HELP
}

die() { printf 'Tauris: %s\n' "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null || die "Missing $1. $2"; }

# Only install when the checkout or Node toolchain requires it.
prepare_ui() {
  need node 'Install Node.js 24 LTS.'
  need npm 'Install Node.js 24 LTS with npm.'
  local key
  key=$(node scripts/cache-key.mjs)
  if [[ ! -f node_modules/.bin/vite || ! -f node_modules/.tauris-deps || $(<node_modules/.tauris-deps) != "$key" ]]; then
    if [[ $action == audit/--offline && -d node_modules ]]; then
      die 'The app dependency cache is out of date. Run ./tauris.sh audit online first.'
    fi
    printf 'Installing dependencies from package-lock.json…\n'
    npm ci --include=dev --prefer-offline --no-fund --no-audit
    printf '%s\n' "$key" >node_modules/.tauris-deps
  fi
}

build_ui() {
  local key
  key=$(node scripts/cache-key.mjs web)
  if [[ ! -f dist/index.html || ! -f node_modules/.tauris-web || $(<node_modules/.tauris-web) != "$key" ]]; then
    npm run build
    node scripts/cache-key.mjs web >node_modules/.tauris-web
  fi
}

debug_dir() {
  cargo metadata --no-deps --format-version 1 "${manifest[@]}" |
    "$1" -c 'import json, pathlib, sys; sys.stdout.write(str(pathlib.Path(json.load(sys.stdin)["target_directory"]) / "debug"))'
}

find_python() {
  local python
  for python in python3 python py; do
    if command -v "$python" >/dev/null && "$python" -c 'import sys; sys.exit(sys.version_info.major != 3)' 2>/dev/null; then
      printf '%s\n' "$python"
      return
    fi
  done
  die 'Install Python 3 to run the MCP test.'
}

mcp_test() {
  local python bin
  python=$(find_python)
  "$python" tests/test_desktop_cloud_audit.py
  cargo build "${portable[@]}" --bin tauris-web --bin tauris-mcp
  bin=$(debug_dir "$python")
  TAURIS_TEST_BIN="$bin" "$python" tests/mcp_smoke.py
}

find_browser() {
  if [[ -z ${CHROMIUM_PATH:-} ]]; then
    local browser
    for browser in chromium chromium-browser google-chrome google-chrome-stable; do
      if command -v "$browser" >/dev/null; then
        CHROMIUM_PATH=$(command -v "$browser")
        export CHROMIUM_PATH
        break
      fi
    done
  fi
}

browser_test() {
  build_ui
  find_browser
  if [[ -z ${CHROMIUM_PATH:-} ]]; then
    node_modules/.bin/playwright install --only-shell chromium
  fi
  npm run test:e2e
}

unit_tests() {
  npm run check
  npm test
  cargo test "${portable[@]}"
}

command_name=${1:-start}
target=${2:-}
case "$command_name" in
  help|-h|--help) usage; exit 0 ;;
  release)
    [[ $# == 2 ]] || die 'Use ./tauris.sh release X.Y.Z.'
    need gh 'Install the GitHub CLI and sign in as the maintainer.'
    exec "$(find_python)" scripts/cut-release.py "$target"
    ;;
  start|build) target=${target:-web} ;;
  test) target=${target:-all} ;;
esac
action="$command_name/$target"
if (( $# > 2 )); then usage >&2; exit 2; fi
if [[ $action == build/android || $action == test/android ]]; then
  need java 'Install JDK 21.'
  need javac 'Install a full JDK 21.'
  [[ -n ${ANDROID_HOME:-} ]] || die 'Set ANDROID_HOME to the Android SDK directory. See docs/mobile.md.'
  prepare_ui
  npm run build:reader
  if [[ $action == build/android ]]; then
    (cd android && ./gradlew assembleRelease)
    exec bash scripts/sign-android.sh
  fi
  need cargo 'Install stable Rust from https://rustup.rs/.'
  node_modules/.bin/svelte-check --tsconfig mobile/tsconfig.json
  find_browser
  if [[ -z ${CHROMIUM_PATH:-} ]]; then
    node_modules/.bin/playwright install --only-shell chromium
  fi
  node_modules/.bin/playwright test --config mobile/playwright.config.ts
  cargo test --manifest-path src-tauri/Cargo.toml --locked --no-default-features --features phone --lib phone::
  (cd android && ./gradlew assembleDebug assembleDebugAndroidTest)
  echo 'For device integration tests, use the isolated Android companion workflow.'
  exit
fi
if [[ $action == build/desktop && ( $OSTYPE == msys* || $OSTYPE == cygwin* ) ]]; then
  need node 'Install Node.js 24 LTS with npm.'
  exec node scripts/build-windows.mjs
fi
if ! command -v cargo >/dev/null; then
  # Git Bash may use a separate HOME and receive CARGO_HOME as a Windows path.
  for cargo_home in "${CARGO_HOME:-}" "${USERPROFILE:+$USERPROFILE/.cargo}" "$HOME/.cargo"; do
    [[ -n $cargo_home ]] || continue
    if command -v cygpath >/dev/null; then cargo_home=$(cygpath -u "$cargo_home") || continue; fi
    if [[ -x $cargo_home/bin/cargo || -x $cargo_home/bin/cargo.exe ]]; then
      export PATH="$cargo_home/bin:$PATH"
      break
    fi
  done
fi
case "$action" in
  audit/|audit/--offline|start/web|start/desktop|build/web|build/desktop|test/all|test/quick|test/browser|test/native) ui=true ;;
  build/mcp|test/mcp|test/desktop|test/perf) ui=false ;;
  *) usage >&2; exit 2 ;;
esac
need cargo 'Install stable Rust from https://rustup.rs/.'
manifest=(--manifest-path src-tauri/Cargo.toml --locked)
portable=("${manifest[@]}" --no-default-features)
if [[ $action == audit/--offline ]]; then
  export CARGO_NET_OFFLINE=true npm_config_offline=true
fi
if [[ $command_name == test || $command_name == audit ]]; then
  unset TAURIS_DATA_DIR TAURIS_BACKUP_DIR TAURIS_PORT TAURIS_DIST TAURIS_RECOVERY TAURIS_TEST_CHILD_WORKSPACE
fi
if [[ $ui == true ]]; then prepare_ui; fi

case "$action" in
  audit/*)
    # Keep analysis dependencies outside the app install and Windows package.
    key=$(node scripts/cache-key.mjs audit)
    stamp=scripts/audit/node_modules/.tauris-audit
    if [[ ! -f $stamp || $(<"$stamp") != "$key" || ! -f scripts/audit/node_modules/axe-core/axe.min.js || ! -f scripts/audit/node_modules/lighthouse/cli/index.js ]]; then
      if [[ $action == audit/--offline && -d scripts/audit/node_modules ]]; then
        die 'The audit tool cache is out of date. Run ./tauris.sh audit online first.'
      fi
      npm ci --prefix scripts/audit --ignore-scripts --prefer-offline --no-audit --no-fund
      printf '%s\n' "$key" > "$stamp"
    fi
    find_browser
    export TAURIS_AUDIT_BASH="$BASH"
    if command -v cygpath >/dev/null; then
      TAURIS_AUDIT_BASH=$(cygpath -w "$BASH")
      if [[ -n ${CHROMIUM_PATH:-} ]]; then CHROMIUM_PATH=$(cygpath -w "$CHROMIUM_PATH"); fi
    fi
    exec node scripts/audit/run.mjs ${target:+"$target"} ;;
  start/web)
    build_ui
    export TAURIS_DIST="${TAURIS_DIST:-$PWD/dist}"
    exec cargo run --release "${portable[@]}" --bin tauris-web ;;
  start/desktop)
    exec npm run tauri -- dev -- --locked ;;
  build/web)
    build_ui
    cargo build --release "${portable[@]}" --bin tauris-web --bin tauris-mcp
    printf 'Ready. Run ./tauris.sh start\n' ;;
  build/mcp)
    cargo build --release "${portable[@]}" --bin tauris-mcp ;;
  build/desktop)
    case "$OSTYPE" in
      linux*) bundle=deb ;;
      darwin*) bundle=app ;;
      *) die "No desktop packaging target for $OSTYPE." ;;
    esac
    npm run tauri -- build --config src-tauri/resources.json --bundles "$bundle" -- --locked ;;
  test/quick) unit_tests ;;
  test/all)
    bash -n tauris.sh
    npm run test:windows-build
    npm run format:check
    cargo fmt --manifest-path src-tauri/Cargo.toml --check
    cargo clippy "${portable[@]}" --all-targets -- -D warnings
    unit_tests
    mcp_test
    browser_test
    TAURIS_TEST_BIN="$(debug_dir "$(find_python)")" node tests/mcp_images.mjs ;;
  test/mcp) mcp_test ;;
  test/browser) browser_test ;;
  test/desktop)
    cargo clippy "${manifest[@]}" --all-targets -- -D warnings
    cargo test "${manifest[@]}" ;;
  test/native)
    [[ $OSTYPE == linux* ]] || die 'The native smoke test requires Linux and Xvfb.'
    for tool in xvfb-run dbus-run-session xdotool import tesseract python3; do
      need "$tool" 'See the Linux smoke test prerequisites in docs/guide.md.'
    done
    npm run tauri -- build --debug --no-bundle -- --locked
    bin=$(debug_dir python3)
    xvfb-run -a -s '-screen 0 1600x1000x24' dbus-run-session -- bash tests/native-smoke.sh "$bin/tauris" ;;
  test/perf)
    cargo test "${portable[@]}" --release --test performance --test knowledge_latency --test entities --test startup -- --ignored --nocapture ;;
esac
