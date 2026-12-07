#!/usr/bin/env python3
"""Dry-run parity: Python reference vs Rust, on a copied sample.

Builds a synthetic source/target tree in a temp directory from copies of real
archive files (the archive itself is only read), runs both programs with
--dry-run, normalises their output to (action, source, destination) tuples and
compares. Nothing is moved: both programs run in dry-run mode.

Usage: parity_dryrun.py <repo> <binary> <archive> [--proxy-mode MODE] [--tag NAME] [--scan exiftool-scan.json]

--scan is a JSON array from `exiftool -j -n -r ...` over the archive (fields
Directory, FileName, FileType, Make, GPSLatitude, DateTimeOriginal, CreateDate,
HDRHeadroom); it is only used to choose sample files.
Needs the real AMAP_KEY/TIANDITU_KEY in the environment (geocoding is live),
the Python reference's dependencies, and exiftool.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

argv = sys.argv[1:]
repo, binary, archive = argv[0], os.path.abspath(argv[1]), os.path.abspath(argv[2])
proxy_mode = argv[argv.index("--proxy-mode") + 1] if "--proxy-mode" in argv else None
tag = argv[argv.index("--tag") + 1] if "--tag" in argv else "run"

scan = json.load(open(argv[argv.index("--scan") + 1] if "--scan" in argv else "/tmp/pscan.json"))


def full(x):
    # pscan.json stores Directory relative to the archive's parent (~/Pictures).
    return os.path.join(os.path.dirname(archive), x["Directory"], x["FileName"])


def pick(pred, n=1):
    return [x for x in scan if pred(x)][:n]


gps = [x for x in scan if x.get("GPSLatitude") is not None and x.get("FileType") in ("HEIC", "JPEG") and x.get("DateTimeOriginal")]
nogps = [x for x in scan if x.get("GPSLatitude") is None and x.get("DateTimeOriginal") and x.get("FileType") == "JPEG"]
notime = pick(lambda x: x.get("FileType") == "JPEG" and not x.get("DateTimeOriginal") and not x.get("CreateDate"))
# videos with GPS (one MOV) to exercise the QuickTime path end to end
vid = pick(lambda x: x.get("FileType") == "MOV" and x.get("GPSLatitude") is not None and "Apple" in str(x.get("Make")), 1)

root = tempfile.mkdtemp(prefix="psc_parity_")
src, dst = os.path.join(root, "src"), os.path.join(root, "dst")
for d in ("keep", "conflict", "same", "nogps", "notime", "video"):
    os.makedirs(os.path.join(src, d))

plan = []  # (category, file)

# 1) six GPS photos from different dates/cities, expected to be archived with a city
chosen, seen_dirs = [], set()
for x in gps:
    if x["Directory"] in seen_dirs:
        continue
    seen_dirs.add(x["Directory"]); chosen.append(x)
    if len(chosen) == 6:
        break
for x in chosen[1:]:                       # first one is reserved for the conflict case
    shutil.copy2(full(x), os.path.join(src, "keep", x["FileName"])); plan.append(("gps-archived", x))

env = dict(os.environ)

with_city = [x for x in chosen if "_" in os.path.basename(x["Directory"])]
assert len(with_city) >= 2, "need GPS files whose archive folder has a city"

# 2) name conflict + 3) same name/same content: first ask the program where these
#    two files would go (the archive folder name may differ from today's geocoding),
#    then plant the target files exactly there.
def dest_of(x):
    probe = tempfile.mkdtemp(prefix="psc_probe_", dir=root)
    os.makedirs(os.path.join(probe, "in"))
    shutil.copy2(full(x), os.path.join(probe, "in", x["FileName"]))
    r = subprocess.run([binary, os.path.join(probe, "in"), os.path.join(probe, "out"), "--dry-run", "--infer-city"]
                       + (["--proxy-mode", proxy_mode] if proxy_mode else []), capture_output=True, text=True, env=env)
    m = re.search(r"^\[归档\] .+? -> (.+)$", r.stdout, re.M)
    dest = m.group(1).strip() if m else None
    if dest:
        # The Rust CLI prints paths relative to the common parent of source and
        # target (here the probe dir); convert to a path relative to the target root.
        if not os.path.isabs(dest):
            dest = os.path.join(probe, dest)
        dest = os.path.relpath(dest, os.path.join(probe, "out"))
    shutil.rmtree(probe)
    return dest

cx, sx = with_city[0], with_city[1]
cx_dest, sx_dest = dest_of(cx), dest_of(sx)
assert cx_dest and sx_dest, "could not determine destination folders"
conf_dir, conflict_name = os.path.join(dst, os.path.dirname(cx_dest)), os.path.basename(cx_dest)
os.makedirs(conf_dir)
open(os.path.join(conf_dir, conflict_name), "wb").write(b"EXISTING-DIFFERENT-CONTENT")
print("conflict planted at:", os.path.relpath(os.path.join(conf_dir, conflict_name), root))
shutil.copy2(full(cx), os.path.join(src, "conflict", cx["FileName"])); plan.append(("name-conflict", cx))

same_dir, same_name = os.path.join(dst, os.path.dirname(sx_dest)), os.path.basename(sx_dest)
os.makedirs(same_dir, exist_ok=True)
shutil.copy2(full(sx), os.path.join(same_dir, same_name))
shutil.copy2(full(sx), os.path.join(src, "same", sx["FileName"])); plan.append(("same-name-same-content", sx))

# 4) content duplicate inside the source under two names (order-independent check: multiset)
dx = with_city[2] if len(with_city) > 2 else with_city[0]
shutil.copy2(full(dx), os.path.join(src, "keep", "dupA_" + dx["FileName"])); plan.append(("content-dup-A", dx))
shutil.copy2(full(dx), os.path.join(src, "nogps", "dupB_" + dx["FileName"])); plan.append(("content-dup-B", dx))

# 5) no-GPS photo taken within 12h of a GPS photo (city inference)
import datetime as _dt
def when(x):
    return _dt.datetime.strptime(x["DateTimeOriginal"][:19], "%Y:%m:%d %H:%M:%S")
inferred = None
for g in chosen:
    for n in nogps:
        if abs((when(n) - when(g)).total_seconds()) <= 12 * 3600 and n["Directory"].split("_")[0] == g["Directory"].split("_")[0]:
            inferred = (g, n); break
    if inferred:
        break
if inferred:
    shutil.copy2(full(inferred[1]), os.path.join(src, "nogps", inferred[1]["FileName"])); plan.append(("no-gps-infer", inferred[1]))

# 6) a photo without any time (must be skipped by both)
if notime:
    shutil.copy2(full(notime[0]), os.path.join(src, "notime", notime[0]["FileName"])); plan.append(("no-time", notime[0]))

# 7) one GPS video
if vid:
    shutil.copy2(full(vid[0]), os.path.join(src, "video", vid[0]["FileName"])); plan.append(("gps-video", vid[0]))

env = dict(os.environ)


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True, env=env, cwd=repo)
    return r.returncode, r.stdout + "\n" + r.stderr


def norm(path):
    path = path.strip()
    # Round 3 prints fully resolved absolute paths (/var -> /private/var etc.):
    # realpath both sides before relativising.
    return os.path.relpath(os.path.realpath(os.path.abspath(path)), os.path.realpath(root))


py_cmd = ["python3", os.path.join(repo, "reference/python/photo_sort_date_city.py"), src, dst, "--dry-run", "--infer-city"]
rs_cmd = [binary, src, dst, "--dry-run", "--infer-city"] + (["--proxy-mode", proxy_mode] if proxy_mode else [])
py_rc, py_out = run(py_cmd)
rs_rc, rs_out = run(rs_cmd)
open(os.path.join(tempfile.gettempdir(), f"parity_{tag}_python.txt"), "w").write(py_out)
open(os.path.join(tempfile.gettempdir(), f"parity_{tag}_rust.txt"), "w").write(rs_out)


def parse_python(out):
    rows, pending_conflict = [], None
    for line in out.splitlines():
        m = re.match(r"^\[(归档|重复) \(dry-run\)\] (.+?) -> (.+)$", line)
        if m:
            act, s_, d = m.group(1), m.group(2), m.group(3).replace("会放入", "").strip()
            if "已是相同内容" in d:
                d = d.split("副本放入")[1].strip()
            rows.append(("归档" if act == "归档" else "重复", norm(s_), norm(d)))
            continue
        m = re.match(r"^\[重名但内容不同 \(dry-run\)\] (.+)$", line)
        if m:
            pending_conflict = m.group(1)
            continue
        m = re.match(r"^\s+目标 (.+?) 内容不同 -> 原样保留; 源文件放入 (.+)$", line)
        if m and pending_conflict:
            rows.append(("重名冲突", norm(pending_conflict), norm(m.group(2))))
            pending_conflict = None
            continue
        m = re.match(r"^\[跳过\] 无拍摄时间: (.+)$", line)
        if m:
            rows.append(("跳过", norm(m.group(1)), None))
    return rows


def parse_rust(out):
    rows = []
    for line in out.splitlines():
        m = re.match(r"^\[([^\]]+)\] (.+?) -> (.+)$", line)
        if not m:
            continue
        act, dest = m.group(1), m.group(3)
        # Round 3 labels skips with the reason ("跳过：无拍摄时间"); fold to 跳过.
        if act.startswith("跳过"):
            rows.append(("跳过", norm(m.group(2)), None))
            continue
        dest = norm(dest)
        rows.append((act, norm(m.group(2)), dest))
    return rows


py_rows, rs_rows = parse_python(py_out), parse_rust(rs_out)
# The Rust planner reserves names (a_1.ext, a_2.ext) so two sources are never
# planned onto one path. The Python dry-run does not: it only avoids collisions
# on disk while executing. Give later Python rows the same _N suffix so the two
# plans are compared on the decisions, not on that artefact.
seen_dest = {}
for i, (act, src_, dest_) in enumerate(py_rows):
    if dest_ is None:
        continue
    seen_dest[dest_] = seen_dest.get(dest_, 0) + 1
    if seen_dest[dest_] > 1:
        stem, ext = os.path.splitext(dest_)
        py_rows[i] = (act, src_, f"{stem}_{seen_dest[dest_] - 1}{ext}")
print(f"cases: {sorted(set(c for c, _ in plan))}")
print(f"sample: {len(plan)} cases | python exit {py_rc}, {len(py_rows)} lines | rust exit {rs_rc}, {len(rs_rows)} lines"
      + (f" | proxy-mode={proxy_mode}" if proxy_mode else ""))
key = lambda r: (r[0], r[1], r[2])
py_set, rs_set = set(py_rows), set(rs_rows)
same = py_set == rs_set
for r in sorted(py_set - rs_set):
    print("  ONLY PYTHON:", r)
for r in sorted(rs_set - py_set):
    print("  ONLY RUST  :", r)
print("cities inferred by Rust:", sorted({os.path.basename(os.path.dirname(r[2])) for r in rs_rows if r[0] == "归档" and r[2]}))
if not same:
    print("--- python output head ---"); print("\n".join(py_out.splitlines()[:40]))
    print("--- rust output head ---"); print("\n".join(rs_out.splitlines()[:40]))
print("RESULT:", "IDENTICAL" if same else "DIFFERENT")
shutil.rmtree(root, ignore_errors=True)
sys.exit(0 if same else 1)
