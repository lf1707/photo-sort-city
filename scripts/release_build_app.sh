#!/usr/bin/env bash
# Build a release candidate locally and (optionally) install it as an .app.
#
#   scripts/release_build_app.sh            build + package into dist/
#   scripts/release_build_app.sh --install  also copy the .app into /Applications
#   scripts/release_build_app.sh --launch   --install and then open the app
#
# Used by the review/release session to put an RC build on a real desktop for
# acceptance testing. Uses the same packaging path as the release workflow.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

INSTALL=0
LAUNCH=0
for arg in "$@"; do
  case "$arg" in
    --install) INSTALL=1 ;;
    --launch)  INSTALL=1; LAUNCH=1 ;;
    *) echo "usage: $0 [--install|--launch]" >&2; exit 2 ;;
  esac
done

: "${CARGO_HOME:=$REPO_ROOT/.cargo-home}"
export CARGO_HOME

APP_VERSION="${APP_VERSION:-$(git describe --tags --always 2>/dev/null || echo dev)}"
export APP_VERSION
echo "==> APP_VERSION=$APP_VERSION"

echo "==> cargo build --release"
cargo build --release

ARCH="$(uname -m)"
case "$ARCH" in
  arm64)  TARGET="aarch64-apple-darwin" ;;
  x86_64) TARGET="x86_64-apple-darwin" ;;
  *) echo "unsupported arch: $ARCH" >&2; exit 1 ;;
esac

echo "==> package ($TARGET)"
rm -rf dist
bash scripts/release_package.sh \
  --target "$TARGET" \
  --version "$APP_VERSION" \
  --binary "target/release/photo_sort_city" \
  --icon assets/icon.png \
  --out dist

echo "==> version check"
"target/release/photo_sort_city" --version

ARCHIVE="$(ls dist/PhotoSortCity-"$APP_VERSION"-macos-*.zip 2>/dev/null | head -1 || true)"
[ -n "$ARCHIVE" ] || { echo "no archive produced" >&2; exit 1; }
echo "==> built $ARCHIVE"

if [ "$INSTALL" = 1 ]; then
  STAGE="$(mktemp -d)"
  trap 'rm -rf "$STAGE"' EXIT
  ditto -x -k "$ARCHIVE" "$STAGE"
  APP="$(find "$STAGE" -maxdepth 1 -name '*.app' | head -1)"
  [ -n "$APP" ] || { echo "no .app inside the archive" >&2; exit 1; }
  echo "==> install $(basename "$APP") -> /Applications"
  rm -rf "/Applications/$(basename "$APP")"
  ditto "$APP" "/Applications/$(basename "$APP")"
  # ad-hoc signature does not survive nothing; re-sign in place to be safe
  codesign --force --deep --sign - "/Applications/$(basename "$APP")" >/dev/null 2>&1 || true
  if [ "$LAUNCH" = 1 ]; then
    echo "==> launch"
    open "/Applications/$(basename "$APP")"
  else
    echo "==> installed. first launch: right-click -> Open, or"
    echo "    xattr -dr com.apple.quarantine '/Applications/$(basename "$APP")'"
  fi
fi
