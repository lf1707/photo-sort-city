#!/usr/bin/env bash
# Package one release build into a distributable archive.
#
# Used by .github/workflows/release.yml on every platform runner.
#
#   --target   Rust target triple (decides the package format)
#   --version  version string baked into file names (tag name, or dev-<sha>)
#   --binary   path to the built executable
#   --icon     path to assets/icon.png (1024x1024)
#   --out      output directory for the archive
#
# Output file names:
#   PhotoSortCity-<version>-macos-<arm64|x86_64>.zip     (.app inside)
#   PhotoSortCity-<version>-windows-x86_64.zip           (portable folder)
#   PhotoSortCity-<version>-linux-x86_64.tar.gz
#
# Nothing is signed with a developer certificate. On macOS the bundle gets an
# ad-hoc signature, which is the minimum an Apple Silicon binary needs to launch.

set -euo pipefail

usage() {
  sed -n '2,20p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
  exit 2
}

die() {
  echo "release_package: error: $*" >&2
  exit 1
}

TARGET="" VERSION="" BINARY="" ICON="" OUT=""

while [ $# -gt 0 ]; do
  case "$1" in
    --target)  TARGET="${2:-}";  shift 2 ;;
    --version) VERSION="${2:-}"; shift 2 ;;
    --binary)  BINARY="${2:-}";  shift 2 ;;
    --icon)    ICON="${2:-}";    shift 2 ;;
    --out)     OUT="${2:-}";     shift 2 ;;
    -h|--help) usage ;;
    *) die "unknown argument: $1" ;;
  esac
done

[ -n "$TARGET" ]  || { echo "--target is required" >&2; usage; }
[ -n "$VERSION" ] || { echo "--version is required" >&2; usage; }
[ -n "$BINARY" ]  || { echo "--binary is required" >&2; usage; }
[ -n "$ICON" ]    || { echo "--icon is required" >&2; usage; }
[ -n "$OUT" ]     || { echo "--out is required" >&2; usage; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[ -f "$BINARY" ] || die "binary not found: $BINARY"
[ -f "$ICON" ]   || die "icon not found: $ICON"

# The version becomes part of a file name: keep it to a safe alphabet.
case "$VERSION" in
  *[!A-Za-z0-9._-]*|"") die "unsafe version string: '$VERSION'" ;;
esac

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

copy_docs() {
  # $1 = destination directory
  local f
  local f
  for f in README.md LICENSE; do
    if [ -f "$REPO_ROOT/$f" ]; then
      cp "$REPO_ROOT/$f" "$1/$f"
    fi
  done
}

make_icns() {
  # $1 = source png, $2 = output icns
  local src="$1" dst="$2" set
  set="$(mktemp -d)/icon.iconset"
  mkdir -p "$set"
  sips -z 16 16     "$src" --out "$set/icon_16x16.png"      > /dev/null
  sips -z 32 32     "$src" --out "$set/icon_16x16@2x.png"   > /dev/null
  sips -z 32 32     "$src" --out "$set/icon_32x32.png"      > /dev/null
  sips -z 64 64     "$src" --out "$set/icon_32x32@2x.png"   > /dev/null
  sips -z 128 128   "$src" --out "$set/icon_128x128.png"    > /dev/null
  sips -z 256 256   "$src" --out "$set/icon_128x128@2x.png" > /dev/null
  sips -z 256 256   "$src" --out "$set/icon_256x256.png"    > /dev/null
  sips -z 512 512   "$src" --out "$set/icon_256x256@2x.png" > /dev/null
  sips -z 512 512   "$src" --out "$set/icon_512x512.png"    > /dev/null
  sips -z 1024 1024 "$src" --out "$set/icon_512x512@2x.png" > /dev/null
  iconutil -c icns "$set" -o "$dst"
}

case "$TARGET" in
  *-apple-darwin)
    ARCH="${TARGET%%-*}"
    case "$ARCH" in
      aarch64) ARCH="arm64" ;;
      x86_64)  ARCH="x86_64" ;;
      *) die "unsupported Apple architecture: $ARCH" ;;
    esac
    APP="$WORK/Photo Sort City.app"
    mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
    cp "$BINARY" "$APP/Contents/MacOS/photo_sort_city"
    chmod +x "$APP/Contents/MacOS/photo_sort_city"

    # CFBundleShortVersionString must be strictly numeric (X[.Y[.Z]]); a
    # pre-release suffix such as "-rc.1" is dropped there but kept in the
    # human-readable version string.
    if [[ "$VERSION" =~ ^v?([0-9]+(\.[0-9]+){0,2}) ]]; then
      SHORT="${BASH_REMATCH[1]}"
    else
      SHORT="0.0.0"
    fi
    sed -e "s|@SHORT_VERSION@|$SHORT|g" -e "s|@VERSION@|$VERSION|g" \
      "$REPO_ROOT/packaging/macos/Info.plist" > "$APP/Contents/Info.plist"

    make_icns "$ICON" "$APP/Contents/Resources/icon.icns"
    copy_docs "$APP/Contents/Resources"

    codesign --force --deep --sign - "$APP"
    codesign --verify --deep --strict "$APP"

    NAME="PhotoSortCity-${VERSION}-macos-${ARCH}.zip"
    ditto -c -k --keepParent "$APP" "$OUT/$NAME"
    ;;

  *-pc-windows*)
    STAGE="$WORK/PhotoSortCity"
    mkdir -p "$STAGE"
    cp "$BINARY" "$STAGE/photo_sort_city.exe"
    cp "$ICON" "$STAGE/icon.png"
    copy_docs "$STAGE"
    NAME="PhotoSortCity-${VERSION}-windows-x86_64.zip"
    if command -v 7z > /dev/null 2>&1; then
      (cd "$WORK" && 7z a -tzip -bso0 -bsp0 "$OUT/$NAME" "PhotoSortCity")
    elif command -v zip > /dev/null 2>&1; then
      (cd "$WORK" && zip -q -r "$OUT/$NAME" "PhotoSortCity")
    else
      powershell -NoProfile -Command \
        "Compress-Archive -Path '$STAGE' -DestinationPath '$OUT/$NAME' -Force"
    fi
    ;;

  *-linux-*)
    STAGE="$WORK/PhotoSortCity"
    mkdir -p "$STAGE"
    cp "$BINARY" "$STAGE/photo_sort_city"
    chmod +x "$STAGE/photo_sort_city"
    cp "$ICON" "$STAGE/icon.png"
    copy_docs "$STAGE"
    NAME="PhotoSortCity-${VERSION}-linux-x86_64.tar.gz"
    (cd "$WORK" && tar -czf "$OUT/$NAME" "PhotoSortCity")
    ;;

  *)
    die "unsupported target: $TARGET"
    ;;
esac

[ -f "$OUT/$NAME" ] || die "archive was not created: $OUT/$NAME"
echo "release_package: created $OUT/$NAME"
