#!/usr/bin/env python3
"""Compare the Rust `meta-dump` output against exiftool for a whole tree.

Usage:
    compare_meta.py <photo_sort_city binary> <tree> [--out report.json]

Reference semantics (what the Rust program is specified to produce):
  datetime  images : EXIF DateTimeOriginal, else EXIF CreateDate
            videos : QuickTime Keys CreationDate (local wall time, offset dropped),
                     else QuickTime CreateDate (UTC -> local time zone)
  lat/lon   signed decimal degrees, 6 dp
  make      IFD0 Make
  hdr_headroom  Apple MakerNote HDRHeadroom (float) or None

Exit code 0 = every file matches; 1 = at least one mismatch; 2 = tool failure.
Only reads the tree; never writes into it.
"""
import json
import math
import os
import subprocess
import sys
import tempfile
from datetime import datetime, timezone

EXTS = ["dng", "jpg", "jpeg", "heic", "heif", "png", "tif", "tiff", "webp", "mov", "mp4"]
VIDEO = {"MOV", "MP4"}


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def exiftool_ref(tree):
    args = ["exiftool", "-j", "-q", "-q", "-n", "-r"]
    for e in EXTS:
        args += ["-ext", e]
    args += ["-FileType", "-SourceFile", "-Make", "-DateTimeOriginal", "-CreateDate",
             "-CreationDate", "-GPSLatitude", "-GPSLongitude", "-HDRHeadroom"]
    r = run(args + [tree])
    if r.returncode != 0:
        raise SystemExit(f"exiftool failed: {r.stderr[:500]}")
    out = {}
    for item in json.loads(r.stdout or "[]"):
        out[item.get("SourceFile")] = item
    return out


def parse_dt(s):
    if not s or not isinstance(s, str):
        return None
    s = s.strip()
    for fmt in ("%Y:%m:%d %H:%M:%S", "%Y-%m-%d %H:%M:%S"):
        try:
            return datetime.strptime(s, fmt)
        except ValueError:
            pass
    return None


def ref_values(item):
    ftype = (item.get("FileType") or "").upper()
    is_video = ftype in VIDEO
    dt = None
    src = "none"
    if is_video:
        # exiftool prints this as "2026:06:06 20:21:42+08:00" (document format)
        # when no -d option is given; accept the ISO form too.
        cd = item.get("CreationDate")
        if isinstance(cd, str) and len(cd) >= 19:
            head = cd[:19].replace(":", "-", 2) if cd[4] == ":" else cd[:19]
            try:
                dt = datetime.fromisoformat(head)
                src = "quicktime"
            except ValueError:
                dt = None
        if dt is None:
            q = parse_dt(item.get("CreateDate"))
            if q is not None:
                # QuickTime CreateDate is UTC.
                dt = q.replace(tzinfo=timezone.utc).astimezone().replace(tzinfo=None)
                src = "quicktime"
    else:
        dt = parse_dt(item.get("DateTimeOriginal")) or parse_dt(item.get("CreateDate"))
        if dt is not None:
            src = "exif"
    lat, lon = item.get("GPSLatitude"), item.get("GPSLongitude")
    if not isinstance(lat, (int, float)) or not isinstance(lon, (int, float)):
        lat = lon = None
    head = item.get("HDRHeadroom")
    head = float(head) if isinstance(head, (int, float)) else None
    return {
        "datetime": dt.strftime("%Y-%m-%dT%H:%M:%S") if dt else None,
        "datetime_source": src,
        "lat": round(float(lat), 6) if lat is not None else None,
        "lon": round(float(lon), 6) if lon is not None else None,
        "make": (item.get("Make") or "").strip() or None,
        "hdr_headroom": round(head, 6) if head is not None else None,
    }


def norm_path(p):
    return os.path.normcase(os.path.realpath(os.path.normpath(p)))


def num_eq(a, b, tol):
    if a is None or b is None:
        return a is None and b is None
    return math.isclose(float(a), float(b), abs_tol=tol)


def main():
    argv = sys.argv[1:]
    if len(argv) < 2:
        print(__doc__)
        return 2
    binary, tree = argv[0], os.path.abspath(argv[1])
    out_path = argv[argv.index("--out") + 1] if "--out" in argv else None
    if not os.path.isdir(tree):
        print(f"not a directory: {tree}")
        return 2

    r = run([binary, "meta-dump", tree])
    if r.returncode != 0:
        print(f"meta-dump failed (exit {r.returncode}): {r.stderr[:800]}")
        return 2
    try:
        rust = json.loads(r.stdout)
    except json.JSONDecodeError as e:
        print(f"meta-dump output is not JSON: {e}")
        return 2
    rust_by = {norm_path(x["path"]): x for x in rust}
    ref = exiftool_ref(tree)

    rows, n_match, n_diff, nonstandard_format = [], 0, 0, []
    only_rust = sorted(set(rust_by) - {norm_path(k) for k in ref})
    only_ref = sorted({norm_path(k) for k in ref} - set(rust_by))
    for path in sorted({norm_path(k) for k in ref} & set(rust_by)):
        got, want = rust_by[path], ref_values(ref[next(k for k in ref if norm_path(k) == path)])
        diffs = []
        # Compare values; separator style (T vs space) is reported separately.
        g_dt = (got.get("datetime") or "").replace(" ", "T") or None
        if g_dt != want["datetime"]:
            diffs.append(f"datetime rust={got.get('datetime')} exiftool={want['datetime']}")
        elif got.get("datetime") is not None and "T" not in got["datetime"]:
            nonstandard_format.append(path.replace(tree, "<tree>"))
        if (got.get("lat") is None) != (want["lat"] is None) or not num_eq(got.get("lat"), want["lat"], 1e-6):
            diffs.append(f"lat rust={got.get('lat')} exiftool={want['lat']}")
        if (got.get("lon") is None) != (want["lon"] is None) or not num_eq(got.get("lon"), want["lon"], 1e-6):
            diffs.append(f"lon rust={got.get('lon')} exiftool={want['lon']}")
        if (got.get("hdr_headroom") is None) != (want["hdr_headroom"] is None) or not num_eq(
                got.get("hdr_headroom"), want["hdr_headroom"], 1e-4):
            diffs.append(f"hdr_headroom rust={got.get('hdr_headroom')} exiftool={want['hdr_headroom']}")
        if (got.get("make") or None) != want["make"]:
            diffs.append(f"make rust={got.get('make')!r} exiftool={want['make']!r}")
        if diffs:
            n_diff += 1
            rows.append({"path": path.replace(tree, "<tree>"), "type": ref[next(k for k in ref if norm_path(k) == path)].get("FileType"), "diffs": diffs})
        else:
            n_match += 1

    print(f"files: rust={len(rust_by)} exiftool={len(ref)} matched={n_match} differ={n_diff}")
    print(f"only in rust: {len(only_rust)}  only in exiftool: {len(only_ref)}")
    for p in only_rust[:10]:
        print("  only-rust:", p.replace(tree, "<tree>"))
    for p in only_ref[:10]:
        print("  only-exiftool:", p.replace(tree, "<tree>"))
    by_type = {}
    for row in rows:
        by_type[row["type"]] = by_type.get(row["type"], 0) + 1
    print("differ by type:", by_type)
    kinds = {}
    for row in rows:
        for d in row["diffs"]:
            kinds[d.split(" ")[0]] = kinds.get(d.split(" ")[0], 0) + 1
    print("differ by field:", kinds)
    print(f"datetime uses 'YYYY-MM-DD HH:MM:SS' instead of the specified 'T' separator in {len(nonstandard_format)} files")
    for row in rows[:40]:
        print("DIFF", row["path"])
        for d in row["diffs"]:
            print("      ", d)
    if len(rows) > 40:
        print(f"... {len(rows) - 40} more")
    if out_path:
        with open(out_path, "w", encoding="utf-8") as fh:
            json.dump({"matched": n_match, "differ": n_diff, "only_rust": only_rust, "nonstandard_datetime_format": len(nonstandard_format),
                       "only_ref": only_ref, "rows": rows}, fh, ensure_ascii=False, indent=1)
        print("report:", out_path)
    return 1 if (n_diff or only_rust or only_ref) else 0


if __name__ == "__main__":
    # Keep scratch files out of the photo tree.
    os.environ.setdefault("TMPDIR", tempfile.gettempdir())
    sys.exit(main())
