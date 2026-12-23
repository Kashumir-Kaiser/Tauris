#!/usr/bin/env bash
# Run the actual publication step offline with disposable assets and no GitHub credentials.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/bin"
# Only these local utilities are available to the workflow, even if its commands change.
for tool in base64 cat cmp cp cut grep jq ls sha256sum; do
  ln -s "$(command -v "$tool")" "$tmp/bin/$tool"
done

gh() {
  case "$1 $2" in
    "api "*/contents/*) printf '{"version":"%s"}' "$REMOTE_VERSION" | base64 ;;
    "api "*/git/matching-refs/*)
      if [[ $CASE == lookup-error ]]; then return 45; fi
      if [[ $CASE == existing-tag ]]; then echo refs/tags/v1.1.0; fi ;;
    "api "*/commits/*) echo "$GITHUB_SHA" ;;
    "api "*/releases/123)
      for asset in remote/*; do
        jq -n --arg name "${asset##*/}" --arg hash "$(sha256sum "$asset" | cut -d' ' -f1)" \
          '{name:$name, digest:("sha256:"+$hash), state:"uploaded"}'
      done | jq -s . ;;
    "release view")
      [[ -f target ]] || return 1
      case "$5" in
        isDraft) cat draft ;;
        isDraft,targetCommitish) printf '{"isDraft":%s,"targetCommitish":"%s"}' "$(cat draft)" "$(cat target)" ;;
        assets) ls -1 remote ;;
        apiUrl) echo https://example.invalid/releases/123 ;;
        *) return 2 ;;
      esac ;;
    "release create") echo create >>writes; echo "$6" >target; echo true >draft ;;
    "release upload")
      [[ ! -e remote/$4 ]] || return 2
      echo upload >>writes
      cp "$4" remote/
      if [[ $CASE == bad-upload ]]; then echo corrupt >>"remote/$4"; fi ;;
    "release edit") [[ $4 == --draft=false && $5 == --latest ]] || return 2
      echo publish >>writes; echo false >draft ;;
    *) return 2 ;;
  esac
}
curl() {
  local url=${@: -3:1} dest=${!#}
  [[ $(cat draft) == false ]] || return 2
  cp "remote/${url##*/}" "$dest"
  if [[ $CASE == bad-download ]]; then echo corrupt >>"$dest"; fi
}

# Extract just the first run block in the publish job without a YAML dependency.
declare -f gh curl >"$tmp/run"
awk '/^  publish:$/ {job=1} job && /^        run: [|]$/ {emit=1; next}
     emit && /^          / {print substr($0,11); next} emit && NF {exit}' \
    .github/workflows/publish-windows.yml >>"$tmp/run"
for mode in fresh partial published bad-draft bad-upload bad-download wrong-sha existing-tag lookup-error bad-file wrong-version; do
  mkdir -p "$tmp/$mode/remote" "$tmp/$mode/download"
  cd "$tmp/$mode"
  touch writes
  echo windows >Tauris-Setup-x64.exe
  echo mobile >Tauris-Mobile.apk
  for file in Tauris-Setup-x64.exe Tauris-Mobile.apk; do sha256sum "$file" | tee "$file.sha256"; done >SHA256SUMS.txt
  version=1.1.0
  case "$mode" in
    partial|published|bad-draft|wrong-sha)
      echo commit >target; echo true >draft; cp Tauris-Mobile.apk remote/
      case "$mode" in
        published) echo false >draft; cp Tauris* SHA256SUMS.txt remote/ ;;
        bad-draft) echo corrupt >remote/Tauris-Mobile.apk ;;
        wrong-sha) echo other >target ;;
      esac ;;
    bad-file) echo corrupt >Tauris-Mobile.apk ;;
    wrong-version) version=1.1.1 ;;
  esac
  result=ok
  env -i PATH="$tmp/bin" CASE="$mode" VERSION=1.1.0 REMOTE_VERSION="$version" GITHUB_SHA=commit \
    GH_REPO=test/test GITHUB_SERVER_URL=https://example.invalid GITHUB_RUN_ID=1 RUNNER_TEMP=download \
    "$BASH" "$tmp/run" >log 2>&1 || result=failed
  case "$mode" in
    fresh) expected='ok create upload upload upload upload upload publish' ;;
    partial) expected='ok upload upload upload upload publish' ;;
    published) expected='ok' ;;
    bad-draft) expected='failed upload upload upload upload' ;;
    bad-upload) expected='failed create upload upload upload upload upload' ;;
    bad-download) expected='failed create upload upload upload upload upload publish' ;;
    *) expected='failed' ;;
  esac
  actual=$({ echo "$result"; cat writes; } | paste -sd " " -)
  if [[ "$actual" != "$expected" ]]; then
    echo "$mode expected '$expected', got '$actual'"; cat log; exit 1
  fi
  echo "PASS $mode"
done
