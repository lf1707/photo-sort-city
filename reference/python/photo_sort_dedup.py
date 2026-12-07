#!/usr/bin/env python3
"""
Sort ~/Pictures by date + city, dedup by SHA256, and **delete** duplicates
(no Duplicates/ folder). Excludes the 4 app-library bundles.

Differences from photo_sort_date_city.py:
  - Walks source but **skips** Photos Library.photoslibrary / Capture One Library /
    Aperture Library.migratedaplibrary / Photo Booth Library (and any Duplicates/).
  - Content-duplicates (same SHA256) are **deleted**, not moved to Duplicates/.
  - Name-conflict (same name, different content at same dest) keeps existing,
    deletes the incoming (no Duplicates/).
  - Reuses the original script's EXIF + reverse-geocode helpers via import.
"""
import os
import sys
import time
import json
import hashlib
import shutil
import tempfile
from datetime import datetime, timedelta
from pathlib import Path

# Make the original script importable
sys.path.insert(0, str(Path(__file__).resolve().parent))
from photo_sort_date_city import (  # noqa: E402
    get_exif_metadata,
    reverse_geocode_city,
    compute_sha256,
)
import exiftool as _exiftool_mod  # noqa: E402


def robust_get_exif_metadata(et, files, batch_size=50):
    """Read EXIF with per-file fallback: if a batch fails, read each file
    individually and skip any that exiftool can't parse."""
    from datetime import datetime as _dt
    result = []
    for i in range(0, len(files), batch_size):
        batch = files[i : i + batch_size]
        try:
            data_list = et.get_metadata(batch)
        except Exception:
            # batch failed (one bad file poisons the whole call) -> per-file,
            # ACCUMULATE results (keeping only the last one silently lost files)
            data_list = []
            for p in batch:
                try:
                    data_list.extend(et.get_metadata([p]))
                except Exception:
                    pass
        for item in data_list:
            source = item.get("SourceFile")
            if not source:
                continue
            dt_orig = item.get("DateTimeOriginal") or item.get("EXIF:DateTimeOriginal")
            create = item.get("CreateDate") or item.get("File:ModifyDate")
            dt = None
            for fmt in ("%Y:%m:%d %H:%M:%S", "%Y-%m-%d %H:%M:%S"):
                for s in (dt_orig, create):
                    if s:
                        try:
                            dt = _dt.strptime(s, fmt)
                            break
                        except ValueError:
                            pass
                if dt:
                    break
            lat = item.get("GPSLatitude") or item.get("EXIF:GPSLatitude")
            lon = item.get("GPSLongitude") or item.get("EXIF:GPSLongitude")
            try:
                if lat is not None and lon is not None:
                    lat = float(lat)
                    lon = float(lon)
            except (TypeError, ValueError):
                lat = lon = None
            result.append({"path": source, "datetime": dt, "lat": lat, "lon": lon})
    return result

# ---------- config ----------
ROOT = Path(os.path.expanduser("~/Pictures"))
# dirs to skip entirely (app bundles + any Duplicates/ from prior runs)
SKIP_NAMES = {
    "Photos Library.photoslibrary",
    "Capture One Library",
    "Aperture Library.migratedaplibrary",
    "Photo Booth Library",
    "Duplicates",
    "dt_ready",
    "_deleted_dups",
}
PHOTO_EXT = {
    ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp",
    ".heic", ".heif", ".gif", ".bmp", ".dng",
    ".mov", ".mp4", ".avi", ".mkv", ".3gp",
}
# NOTE(reference copy): the original script hardcoded two private, per-machine
# paths here. They are redirected to the system temp dir so this copy carries
# no personal paths. Nothing else differs from the original.
LOG = Path(tempfile.gettempdir()) / "sort_dedup_progress.log"
# 地理编码缓存落盘: dry-run 和正式跑共用, 9922 条 GPS 反查(~50 分钟)只做一遍
GEO_CACHE = Path(tempfile.gettempdir()) / "geocode_cache.json"


GEO_PROXY: str | None = None


def _no_proxy_for_geo():
    """高德/天地图必须直连: 本机 .zshrc 导出的代理(HTTPS_PROXY=127.0.0.1:8080 /
    https_proxy=socks5://127.0.0.1:1081)让每个地理编码请求从 0.12s 拖到 2.2s
    (18x), 批量跑等于瘫痪。剥掉代理环境变量让 requests/urllib 直连。
    但 openstreetmap.org(墙内 DNS 污染, 直连必挂)必须单独走代理, 所以剥之前
    先把代理地址存进 GEO_PROXY, 只给 Nominatim 用。"""
    global GEO_PROXY
    GEO_PROXY = (os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
                 or os.environ.get("HTTP_PROXY") or os.environ.get("http_proxy"))
    for k in list(os.environ):
        if k.lower() in {"http_proxy", "https_proxy", "all_proxy",
                         "ftp_proxy", "socks_proxy"}:
            os.environ.pop(k, None)
    os.environ["NO_PROXY"] = "*"
    os.environ["no_proxy"] = "*"


def _force_ipv4():
    """阿里云 IPv6 地址偶发黑洞(SYN_SENT 卡死): getaddrinfo 把 IPv6 排在前,
    requests 不做 happy-eyeballs, 要等满 timeout(10s) 才试下一个地址。
    IPv4(106.11.28.110)稳定 0.12s, 强制只返回 IPv4。"""
    import socket as _s
    _orig = _s.getaddrinfo
    def _v4(host, port, family=0, type=0, proto=0, flags=0):
        res = _orig(host, port, family, type, proto, flags)
        v4 = [r for r in res if r[0] == _s.AF_INET]
        return v4 or res
    _s.getaddrinfo = _v4


def _save_geo_cache(psc_mod):
    try:
        GEO_CACHE.write_text(json.dumps(psc_mod._geo_cache))
    except Exception as e:
        log(f"geocode cache save failed: {e}")


def ts():
    return time.strftime("%Y-%m-%d %H:%M:%S")


def log(msg: str):
    line = f"{ts()} {msg}"
    with open(LOG, "a") as f:
        f.write(line + "\n")
    print(line, flush=True)


def walk_photos(root: Path) -> list[str]:
    """Walk root, skipping SKIP_NAMES, return list of photo file paths."""
    out = []
    for dirpath, dirnames, filenames in os.walk(root):
        # prune skip dirs
        dirnames[:] = [d for d in dirnames if d not in SKIP_NAMES]
        for f in filenames:
            ext = os.path.splitext(f)[1].lower()
            if ext in PHOTO_EXT:
                out.append(os.path.join(dirpath, f))
    return out


DUP_ROOT = ROOT / "_deleted_dups"


def recycle(path: Path) -> bool:
    """Move a duplicate out of the library into _deleted_dups/ (reversible).
    Preserves the original relative path. Never deletes permanently."""
    try:
        rel = path.relative_to(ROOT)
    except ValueError:
        rel = Path(path.name)
    dest = DUP_ROOT / rel
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists():
        i = 1
        while True:
            cand = dest.with_name(f"{dest.stem}__dup{i}{dest.suffix}")
            if not cand.exists():
                dest = cand
                break
            i += 1
    try:
        shutil.move(str(path), str(dest))
        return True
    except Exception as e:
        log(f"  recycle FAILED ({e}), keeping {path.name}")
        return False


def main():
    dry_run = "--dry-run" in sys.argv[1:]
    log(f"=== sort+dedup start (dry_run={dry_run}) root={ROOT} ===")
    _no_proxy_for_geo()
    _force_ipv4()
    log("proxy env stripped + IPv4 forced — geocoding goes DIRECT")

    files = walk_photos(ROOT)
    log(f"collected {len(files)} photo files (bundles excluded)")
    if not files:
        log("no files, abort")
        return

    # 1) EXIF metadata
    log("reading EXIF (batched 50)...")
    et = _exiftool_mod.ExifToolHelper()
    meta_list = robust_get_exif_metadata(et, files)
    log(f"EXIF read done: {len(meta_list)} files")

    # 2) pre-geocode GPS photos, build timeline
    amap_key = os.environ.get("AMAP_KEY")
    tianditu_key = os.environ.get("TIANDITU_KEY")
    # Nominatim 走代理(openstreetmap.org 墙内 DNS 污染, 直连必挂); 高德/天地图直连
    from geopy.geocoders import Nominatim
    import photo_sort_date_city as _psc
    geo_proxies = {"http": GEO_PROXY, "https": GEO_PROXY} if GEO_PROXY else None
    geocoder = Nominatim(user_agent="photo-sort-dedup", proxies=geo_proxies)
    log(f"Nominatim via proxy: {GEO_PROXY or 'DIRECT (no proxy captured)'}")
    # 预载缓存(dry-run 与正式跑共用)
    if GEO_CACHE.exists():
        try:
            _psc._geo_cache.update(json.loads(GEO_CACHE.read_text()))
            log(f"geocode cache loaded: {len(_psc._geo_cache)} entries")
        except Exception as e:
            log(f"geocode cache load failed ({e}), starting fresh")

    gps_cities: dict[str, str | None] = {}
    timeline: list[tuple[datetime, str]] = []
    n_geo = 0
    n_gps = sum(1 for m in meta_list if m["lat"] is not None and m["datetime"] is not None)
    log(f"GPS photos needing geocode: {n_gps}")
    _g0 = time.time()
    for meta in meta_list:
        if meta["lat"] is not None and meta["datetime"] is not None:
            _k = f"{round(meta['lat'], 4)},{round(meta['lon'], 4)}"
            _cached = _k in _psc._geo_cache
            city = reverse_geocode_city(
                meta["lat"], meta["lon"], geocoder, amap_key, tianditu_key
            )
            # rate limit only on real network calls (cache hits are free)
            if not _cached:
                if amap_key:
                    time.sleep(0.2)
                elif tianditu_key:
                    time.sleep(0.3)
                else:
                    time.sleep(1.0)
            gps_cities[meta["path"]] = city
            if city:
                timeline.append((meta["datetime"], city))
                n_geo += 1
            if n_geo % 500 == 0:
                log(f"  geocode progress {n_geo} unique-city hits "
                    f"({n_gps} GPS photos total, {time.time()-_g0:.0f}s)")
                _save_geo_cache(_psc)
    _save_geo_cache(_psc)
    log(f"geocode cache saved: {len(_psc._geo_cache)} entries")
    timeline.sort(key=lambda x: x[0])
    log(f"GPS geocoded: {n_geo}/{len(meta_list)} (timeline {len(timeline)} pts)")

    # 3) process: move to date+city folders, dedup by SHA256, delete dupes
    hash_to_first: dict[str, str] = {}  # content hash -> first dest path
    processed = deleted = skipped_no_time = name_conflicts = 0
    bytes_moved = 0
    total = len(meta_list)
    t0 = time.time()
    last_log = t0
    for idx, meta in enumerate(meta_list):
        path = Path(meta["path"])
        dt = meta["datetime"]
        lat = meta["lat"]
        lon = meta["lon"]

        if dt is None:
            skipped_no_time += 1
            continue

        date_str = dt.strftime("%Y-%m-%d")
        year_str = dt.strftime("%Y")

        city = gps_cities.get(path)
        # infer city from timeline if no GPS (±12h, city must be consistent)
        if city is None and timeline:
            lo = dt - timedelta(hours=12)
            hi = dt + timedelta(hours=12)
            nearby = [c for t, c in timeline if lo <= t <= hi]
            if nearby and len(set(nearby)) == 1:
                city = nearby[0]

        if city:
            city = city.strip().replace(" ", "_")
            folder = f"{year_str}/{date_str}_{city}"
        else:
            folder = f"{year_str}/{date_str}"

        dest_dir = ROOT / folder
        dest_file = dest_dir / path.name

        # if source is already at dest, skip (string compare is unreliable for
        # Chinese folder names: macOS stores NFD, exiftool may return NFC)
        if str(path) == str(dest_file) or (dest_file.exists() and os.path.samefile(path, dest_file)):
            continue

        # compute content hash
        file_hash = compute_sha256(str(path))

        # 3a: content duplicate -> delete the incoming
        if file_hash in hash_to_first:
            first = hash_to_first[file_hash]
            if not dry_run and not recycle(path):
                continue
            deleted += 1
            if idx % 100 == 0:
                log(f"  dedup #{deleted}: deleted {path.name} (first at {first})")
            continue

        # 3b: first occurrence
        if not dest_file.exists():
            hash_to_first[file_hash] = str(dest_file)
            if not dry_run:
                dest_dir.mkdir(parents=True, exist_ok=True)
                shutil.move(str(path), str(dest_file))
                bytes_moved += dest_file.stat().st_size if dest_file.exists() else 0
            processed += 1
        else:
            # 3c: name conflict at same dest, different content
            # keep existing, delete incoming
            existing_hash = compute_sha256(str(dest_file))
            if existing_hash == file_hash:
                # true dup (same name same content) -> recycle
                if not dry_run and not recycle(path):
                    continue
                deleted += 1
                hash_to_first[file_hash] = str(dest_file)
            else:
                # different content, same name -> keep target, archive source with a
                # hash suffix so it is never lost and never re-flagged next run
                name_conflicts += 1
                if dry_run:
                    hash_to_first[file_hash] = str(dest_file)
                    continue
                target = dest_file.with_name(f"{dest_file.stem}__{file_hash[:6]}{dest_file.suffix}")
                i = 1
                while target.exists():
                    target = dest_file.with_name(
                        f"{dest_file.stem}__{file_hash[:6]}_{i}{dest_file.suffix}")
                    i += 1
                try:
                    dest_dir.mkdir(parents=True, exist_ok=True)
                    shutil.move(str(path), str(target))
                except Exception as e:
                    log(f"  name-conflict archive FAILED ({e}), keeping {path.name}")
                    continue
                hash_to_first[file_hash] = str(dest_file)

        # progress every 200 files or 90s
        if idx % 200 == 0 or (time.time() - last_log > 90):
            log(
                f"PROGRESS {idx+1}/{total} moved={processed} "
                f"deleted={deleted} no_time={skipped_no_time} "
                f"name_conf={name_conflicts} {bytes_moved/1e9:.1f}GB "
                f"elapsed={time.time()-t0:.0f}s"
            )
            last_log = time.time()

    log(
        f"=== sort+dedup DONE: moved={processed} deleted={deleted} "
        f"no_time={skipped_no_time} name_conflicts={name_conflicts} "
        f"{bytes_moved/1e9:.2f}GB elapsed={time.time()-t0:.0f}s ==="
    )


if __name__ == "__main__":
    main()
