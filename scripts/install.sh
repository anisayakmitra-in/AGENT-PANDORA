#!/bin/sh
set -eu

fail() {
  printf '%s\n' "pandora installer: $1" >&2
  exit 1
}

version="${PANDORA_VERSION:-v4.4.5}"
printf '%s\n' "$version" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' \
  || fail "PANDORA_VERSION must be a SemVer tag such as v4.4.5"
case "$version" in
  *[!A-Za-z0-9._-]*) fail "PANDORA_VERSION contains unsafe characters" ;;
esac

base="${PANDORA_RELEASE_BASE_URL:-https://github.com/anisayakmitra-in/AGENT-PANDORA/releases/download}"
case "$base" in
  https://*) ;;
  *) fail "PANDORA_RELEASE_BASE_URL must use HTTPS" ;;
esac
case "$base" in
  *\?*|*#*|*@*) fail "PANDORA_RELEASE_BASE_URL must not contain credentials or query parameters" ;;
esac

platform="$(uname -s)"
architecture="$(uname -m)"
case "$platform:$architecture" in
  Linux:x86_64|Linux:amd64) artifact="pandora-x86_64-unknown-linux-gnu" ;;
  Linux:arm64|Linux:aarch64) artifact="pandora-aarch64-unknown-linux-gnu" ;;
  Darwin:x86_64|Darwin:amd64) artifact="pandora-x86_64-apple-darwin" ;;
  Darwin:arm64|Darwin:aarch64) artifact="pandora-aarch64-apple-darwin" ;;
  *) fail "unsupported platform or architecture: $platform $architecture" ;;
esac

install_dir="${PANDORA_INSTALL_DIR:-$HOME/.local/bin}"
temporary="$(mktemp -d "${TMPDIR:-/tmp}/pandora-install.XXXXXX")"
trap 'rm -rf "$temporary"' EXIT INT TERM

download() {
  curl --fail --silent --show-error --location --retry 3 --proto '=https' --tlsv1.2 \
    --output "$2" "$1"
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

base="${base%/}"
download "$base/$version/checksums.txt" "$temporary/checksums.txt"
download "$base/$version/$artifact" "$temporary/$artifact"

expected="$(awk -v name="$artifact" '$2 == name || $2 == "*" name || $2 == "dist/" name || $2 == "*dist/" name { print $1; exit }' "$temporary/checksums.txt")"
printf '%s' "$expected" | grep -Eq '^[0-9A-Fa-f]{64}$' || fail "release checksum is missing or malformed"
actual="$(sha256_file "$temporary/$artifact")"
[ "$(printf '%s' "$actual" | tr '[:upper:]' '[:lower:]')" = "$(printf '%s' "$expected" | tr '[:upper:]' '[:lower:]')" ] \
  || fail "release checksum verification failed"

# Release integrity is verified by default. The checksum manifest is signed with a
# keyless Cosign signature at publication, so an install that skips this step only
# proves the artifact matches a manifest it never authenticated. Skipping requires
# an explicit PANDORA_REQUIRE_SIGNATURE=0, which is a deliberate acceptance of that
# risk rather than the default state.
if [ "${PANDORA_REQUIRE_SIGNATURE:-1}" != "0" ]; then
  cosign_bin="cosign"
  if ! command -v cosign >/dev/null 2>&1; then
    cosign_platform=""
    case "$platform:$architecture" in
      Linux:x86_64|Linux:amd64) cosign_platform="cosign-linux-amd64" ;;
      Linux:arm64|Linux:aarch64) cosign_platform="cosign-linux-arm64" ;;
      Darwin:x86_64|Darwin:amd64) cosign_platform="cosign-darwin-amd64" ;;
      Darwin:arm64|Darwin:aarch64) cosign_platform="cosign-darwin-arm64" ;;
    esac
    if [ -n "$cosign_platform" ]; then
      printf '%s\n' "Fetching cosign to verify release signature..."
      cosign_base="https://github.com/sigstore/cosign/releases/download/v2.4.1"
      if download "$cosign_base/cosign_checksums.txt" "$temporary/cosign_checksums.txt" 2>/dev/null \
        && download "$cosign_base/$cosign_platform" "$temporary/cosign" 2>/dev/null; then
        cosign_expected="$(awk -v name="$cosign_platform" '$2 == name || $2 == "*" name { print $1; exit }' "$temporary/cosign_checksums.txt")"
        printf '%s' "$cosign_expected" | grep -Eq '^[0-9A-Fa-f]{64}$' || fail "cosign checksum is missing or malformed"
        cosign_actual="$(sha256_file "$temporary/cosign")"
        [ "$(printf '%s' "$cosign_actual" | tr '[:upper:]' '[:lower:]')" = "$(printf '%s' "$cosign_expected" | tr '[:upper:]' '[:lower:]')" ] \
          || fail "downloaded cosign binary failed SHA-256 verification"
        chmod 0755 "$temporary/cosign"
        cosign_bin="$temporary/cosign"
      fi
    fi
  fi
  if ! command -v "$cosign_bin" >/dev/null 2>&1 && [ ! -x "$temporary/cosign" ]; then
    fail "cosign is required to verify this release; install it from https://github.com/sigstore/cosign/releases, or set PANDORA_REQUIRE_SIGNATURE=0 to accept an unverified manifest"
  fi
  identity="${PANDORA_COSIGN_IDENTITY:-https://github.com/anisayakmitra-in/AGENT-PANDORA/.github/workflows/release.yml@refs/tags/$version}"
  [ -n "$identity" ] || fail "PANDORA_COSIGN_IDENTITY is required for signature verification"
  download "$base/$version/checksums.txt.sig" "$temporary/checksums.txt.sig"
  download "$base/$version/checksums.txt.pem" "$temporary/checksums.txt.pem"
  if [ "$cosign_bin" = "cosign" ]; then
    cosign verify-blob "$temporary/checksums.txt" \
      --certificate "$temporary/checksums.txt.pem" \
      --signature "$temporary/checksums.txt.sig" \
      --certificate-identity "$identity" \
      --certificate-oidc-issuer "${PANDORA_COSIGN_OIDC_ISSUER:-https://token.actions.githubusercontent.com}" \
      >/dev/null || fail "release signature verification failed"
  else
    "$cosign_bin" verify-blob "$temporary/checksums.txt" \
      --certificate "$temporary/checksums.txt.pem" \
      --signature "$temporary/checksums.txt.sig" \
      --certificate-identity "$identity" \
      --certificate-oidc-issuer "${PANDORA_COSIGN_OIDC_ISSUER:-https://token.actions.githubusercontent.com}" \
      >/dev/null || fail "release signature verification failed"
  fi
fi

mkdir -p "$install_dir"
target="$install_dir/pandora"
[ ! -L "$target" ] || fail "refusing to replace symlink: $target"
staged="$install_dir/.pandora.$$.new"
cp "$temporary/$artifact" "$staged"
chmod 0755 "$staged"
mv -f "$staged" "$target"
printf 'Pandora installed at %s\n' "$target"
