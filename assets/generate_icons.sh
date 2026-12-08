#!/usr/bin/env bash
# Regenerate the application icon and its bundled preview sizes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ICON="$ROOT/assets/icon.png"
ICON_DIR="$ROOT/assets/icons"

python3 "$ROOT/assets/generate_icon.py" --output "$ICON"
mkdir -p "$ICON_DIR"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$ICON" --out "$ICON_DIR/icon_${size}x${size}.png" >/dev/null
done

echo "generated: $ICON"
echo "generated: $ICON_DIR"
