#!/usr/bin/env bash
# Keep signing completely separate from Gradle, third-party build plugins and CI.
set -euo pipefail
umask 077
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
keys=${TAURIS_ANDROID_SIGNING_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/tauris-mobile}
store="$keys/release.p12"
password="$keys/password"
if [[ ${1:-} == --init ]]; then
  mkdir -p "$keys"
  keys=$(cd "$keys" && pwd -P)
  if [[ "$keys" == "$PWD" || "$keys" == "$PWD"/* ]]; then
    echo "Choose a signing directory outside the checkout." >&2
    exit 1
  fi
  if [[ -e $store || -e $password ]]; then
    echo "Signing files already exist. Refusing to replace them." >&2
    exit 1
  fi
  chmod 700 "$keys"
  node -e "require('fs').writeFileSync(process.argv[1], require('crypto').randomBytes(36).toString('base64')+'\\n',{flag:'wx',mode:0o600})" "$password"
  keytool -genkeypair -alias tauris -dname 'CN=Tauris Mobile' -keyalg RSA -keysize 3072 \
    -validity 12000 -keystore "$store" -storetype PKCS12 -storepass:file "$password"
  echo 'Back up the private signing directory securely. Updates need the same key.'
  exit
fi
if [[ ! -s $store || ! -s $password ]]; then
  echo "Restore your signing directory first. Only for a separate new app, run bash scripts/sign-android.sh --init." >&2
  exit 1
fi
tools="${ANDROID_HOME:?Set ANDROID_HOME}/build-tools/36.0.0"
input=${1:-android/app/build/outputs/apk/release/app-release-unsigned.apk}
mkdir -p release
output=release/Tauris-Mobile.apk
"$tools/zipalign" -c -P 16 4 "$input"
"$tools/apksigner" sign --ks "$store" --ks-key-alias tauris --ks-pass "file:$password" \
  --v4-signing-enabled false --out "$output.new" "$input"
"$tools/apksigner" verify --verbose --print-certs "$output.new"
mv "$output.new" "$output"
(cd release && sha256sum Tauris-Mobile.apk >Tauris-Mobile.apk.sha256)
echo "Ready: $output"
