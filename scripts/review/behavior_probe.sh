#!/usr/bin/env bash
# Behaviour probes for photo_sort_city.
#
# Creates ONLY synthetic files inside a fresh temp directory and never touches a
# real photo library. Every probe uses the documented command line as a user
# would type it, so argument-parsing regressions fail here too.
#
# Usage:  scripts/review/behavior_probe.sh <path-to-photo_sort_city>
# Exit:   0 = all probes passed, 1 = at least one probe failed, 2 = cannot run.
# The temp directory is kept (its path is printed) so failures can be inspected.

# shellcheck disable=SC2015  # "[ cond ] && ok ... || bad ..." is the intended form here.
set -u
if [ $# -ne 1 ] || [ ! -x "$1" ]; then
  echo "usage: $0 <path-to-photo_sort_city>" >&2
  exit 2
fi
BIN="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
ROOT="$(mktemp -d "${TMPDIR:-/tmp}/psc_probe.XXXXXX")"
cd "$ROOT" || exit 2
# Isolate HOME so the binary cannot pick up (or persist into) the real user
# configuration: the probes must exercise defaults, not whatever the last GUI
# run saved. Applies on macOS and Linux; Windows needs a different mechanism.
export HOME="$ROOT/home"
mkdir -p "$HOME"
export XDG_CONFIG_HOME="$HOME/.config"

pass=0; fail=0
ok()  { pass=$((pass + 1)); echo "  PASS  $1"; }
bad() { fail=$((fail + 1)); echo "  FAIL  $1"; }
show() { echo "        $1"; }
tree() { find "$1" -type f 2>/dev/null | sed "s#^$1/##" | sort | sed 's/^/        /'; }
# Every synthetic file gets this local mtime, so "mtime fallback" maps to D.
STAMP="202603011000.00"
D="2026/2026-03-01"
stamp() { find "$1" -type f -exec touch -t "$STAMP" {} +; }

echo "### K. documented archive command line is accepted"
mkdir -p K/src; printf 'K1' > K/src/k.jpg; stamp K
"$BIN" K/src K/target --mtime --offline --dry-run > K.out 2>&1; rc=$?
if grep -q "参数错误" K.out; then
  bad "photo_sort_city <源> <目标> is rejected as a parameter error (exit $rc)"
  show "output: $(tr '\n' '|' < K.out | cut -c1-160)"
else
  ok "accepted (exit $rc)"
fi

echo "### A. archive: same name, different content at destination"
show "expect: existing target untouched; source -> Duplicates/$D#dup/"
mkdir -p "A/src" "A/target/$D"
printf 'TARGET-CONTENT' > "A/target/$D/IMG_0001.jpg"
printf 'SOURCE-OTHER'   > A/src/IMG_0001.jpg
stamp A
"$BIN" A/src A/target --mtime --offline > A.out 2>&1; show "exit=$? output: $(tr '\n' '|' < A.out | sed "s#$ROOT/##g" | cut -c1-200)"
[ "$(cat "A/target/$D/IMG_0001.jpg")" = "TARGET-CONTENT" ] && ok "existing target content intact" || bad "existing target content changed"
[ ! -f A/src/IMG_0001.jpg ] && ok "source was archived (left the source dir)" || bad "source was not archived"
[ -f "A/target/Duplicates/$D#dup/IMG_0001.jpg" ] && ok "source landed in Duplicates/$D#dup/" || bad "source is not in Duplicates/$D#dup/"

echo "### B. archive: content duplicate inside the source (second copy must survive)"
mkdir -p B/src/one B/src/two
printf 'SAME-BYTES' > B/src/one/pic_a.jpg
printf 'SAME-BYTES' > B/src/two/pic_b.jpg
stamp B
"$BIN" B/src B/target --mtime --offline > B.out 2>&1
n="$(find B/target -type f \( -name 'pic_a.jpg' -o -name 'pic_b.jpg' \) | wc -l | tr -d ' ')"
[ "$n" = 2 ] && ok "both copies exist in target" || { bad "expected 2 copies in target, found $n"; tree B/target; }

echo "### C. archive: copy mode keeps the source, move mode removes it"
mkdir -p C/src; printf 'C1' > C/src/c.jpg; stamp C
"$BIN" C/src C/target --mtime --offline --copy >/dev/null 2>&1
[ -f C/src/c.jpg ] && [ -f "C/target/$D/c.jpg" ] && ok "copy mode: source kept and target written" || bad "copy mode"
"$BIN" C/src C/target2 --mtime --offline >/dev/null 2>&1
[ ! -f C/src/c.jpg ] && [ -f "C/target2/$D/c.jpg" ] && ok "move mode: source moved" || bad "move mode"

echo "### D. junk files must not be archived"
mkdir -p D/src
printf 'junk' > "D/src/._IMG_9999.jpg"; printf 'store' > D/src/.DS_Store; printf 'real' > D/src/IMG_0001.jpg
stamp D
"$BIN" D/src D/target --mtime --offline >/dev/null 2>&1
if [ -f "D/target/$D/._IMG_9999.jpg" ] || [ -f "D/target/$D/.DS_Store" ]; then
  bad "a junk file was archived as a photo"; tree D/target
else
  ok "._* and .DS_Store not archived"
fi

echo "### E. mtime fallback uses LOCAL time"
show "file modified 2026-03-01 03:00 local must map to 2026-03-01"
mkdir -p E/src; printf 'E1' > E/src/e.jpg; touch -t 202603010300.00 E/src/e.jpg
"$BIN" E/src E/target --mtime --offline >/dev/null 2>&1
[ -f "E/target/$D/e.jpg" ] && ok "date = local date" || { bad "date is not the local date"; tree E/target; }

echo "### F. sidecars with --sidecars in move mode"
show "expect: sidecars move with the photo; an existing sidecar at the target is never overwritten"
mkdir -p "F/src" "F/target/$D"
printf 'F1' > F/src/IMG_0002.dng
printf 'SIDECAR-SRC' > F/src/IMG_0002.dng.xmp
printf 'AAE' > F/src/IMG_0002.AAE
printf 'SIDECAR-EXISTING' > "F/target/$D/IMG_0002.dng.xmp"
stamp F
"$BIN" F/src F/target --mtime --offline --sidecars > F.out 2>&1; show "exit=$? output: $(tr '\n' '|' < F.out | sed "s#$ROOT/##g" | cut -c1-200)"
[ ! -f F/src/IMG_0002.dng.xmp ] && ok ".dng.xmp sidecar moved out of the source" || bad ".dng.xmp sidecar left behind in the source"
[ ! -f F/src/IMG_0002.AAE ] && ok ".AAE sidecar moved out of the source" || bad ".AAE sidecar left behind in the source"
[ "$(cat "F/target/$D/IMG_0002.dng.xmp")" = "SIDECAR-EXISTING" ] && ok "pre-existing sidecar at target not overwritten" || bad "pre-existing sidecar at target was overwritten"
if grep -rq "SIDECAR-SRC" F/target 2>/dev/null; then
  ok "incoming sidecar content was kept under the target"
else
  bad "incoming sidecar content lost (neither moved nor copied anywhere)"
fi

echo "### G. dedup: same name, different content -> renamed with the FIRST 6 hash chars"
mkdir -p "G/$D"
printf 'G-TARGET' > "G/$D/occupied.jpg"
printf 'G-SOURCE' > G/occupied.jpg
stamp G
"$BIN" dedup G --offline > G.out 2>&1
names=()
for f in "G/$D/"*__*; do [ -e "$f" ] && names+=("${f##*/}"); done
if [ "${#names[@]}" -eq 1 ]; then
  h="${names[0]##*__}"; h="${h%%.*}"
  [ "${#h}" = 6 ] && ok "renamed to ${names[0]}" || bad "hash suffix is ${#h} chars, spec says 6: ${names[0]}"
else
  bad "expected one __<hash6> rename, found ${#names[@]}"; tree G
fi

echo "### H. command line flags"
v="$("$BIN" --version 2>&1)"; show "--version: $v"
"$BIN" --help > /dev/null 2>&1 && ok "--help exits 0" || bad "--help exits non-zero"
"$BIN" /nonexistent/dir/xyz H/target --dry-run > H.out 2>&1; rc=$?
if grep -q "参数错误" H.out; then bad "missing source dir is reported as a parameter error"; else ok "missing source dir reported clearly (exit $rc): $(head -1 H.out)"; fi
# --gui must not be handled as --help. A display is required to really open a
# window, so only the mis-routing to the help text is asserted here.
"$BIN" --gui > Hgui.out 2>&1; rc=$?
grep -q "用法" Hgui.out && bad "--gui prints the help text instead of starting the GUI (exit $rc)" || ok "--gui is not treated as --help (exit $rc)"

echo "### I. plan order is deterministic"
mkdir -p I/src
for i in 1 2 3 4 5 6 7 8; do printf 'same' > "I/src/dup_$i.jpg"; done
stamp I
"$BIN" I/src I/target --mtime --offline --dry-run > I1.out 2>&1
"$BIN" I/src I/target --mtime --offline --dry-run > I2.out 2>&1
head -1 I1.out | grep -q "dup_1.jpg -> I/target/$D/dup_1.jpg" && ok "files are visited in sorted order" || { bad "first file visited is not dup_1.jpg (unsorted directory order)"; show "plan: $(tr '\n' '|' < I1.out | cut -c1-200)"; }
cmp -s I1.out I2.out && ok "identical dry-run plans" || bad "plan order differs between runs"

echo "### J. source == target and everything already in place -> nothing to do"
mkdir -p "J/$D"; printf 'J1' > "J/$D/j.jpg"; stamp J
"$BIN" J J --mtime --offline --dry-run > J.out 2>&1
[ -s J.out ] && { bad "in-place tree produced actions:"; show "$(tr '\n' '|' < J.out | sed "s#$ROOT/##g" | cut -c1-200)"; } || ok "no actions"

echo "### L. cancel-and-resume: executing a plan twice is a no-op the second time"
mkdir -p L/src
for i in 1 2 3; do printf 'L%s' "$i" > "L/src/l$i.jpg"; done
stamp L
"$BIN" L/src L/target --mtime --offline --copy > /dev/null 2>&1
"$BIN" L/src L/target --mtime --offline --dry-run > L2.out 2>&1
# With --copy the sources remain, so the rerun reports duplicates; they must go to Duplicates, never overwrite.
if grep -q "^\[归档\].*l[0-9].jpg -> L/target/$D/" L2.out; then
  bad "rerun would archive over existing files"
else
  ok "rerun only classifies the remaining copies as duplicates"
fi

echo
echo "pass=$pass fail=$fail  root=$ROOT"
[ "$fail" -eq 0 ]
