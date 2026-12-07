#!/usr/bin/env python3
"""
按日期 + 地点归档照片（支持 dry-run 和去重），兼容新版 geopy：
目录结构: YYYY/YYYY-MM-DD_<City>（年份一层 + 日期城市一层; 无 GPS 时无城市后缀）
去重规则：
  - 完全重复：SHA256 哈希相同
  - 第一个出现的文件保留到正常目录
  - 后续重复文件放入 Duplicates/YYYY-MM-DD_<City>#dup/

用法:
  python3 photo_sort_date_city.py <源目录> <目标目录> [--dry-run]
"""

import os
import sys
import json
import hashlib
import shutil
import time
from datetime import datetime, timedelta
from pathlib import Path

from geopy.geocoders import Nominatim
from geopy.exc import GeocoderServiceError, GeocoderUnavailable

import requests

import exiftool


# ---------- darktable ProRAW 预处理(并入自 ~/bin/iphone_dng_prep.sh) ----------
# darktable/rawspeed 不支持 iOS 27 浮点 DNG predictor 7 + HDR gain map:
#   1. Adobe DNG Converter 重写 DNG 使其可读
#   2. 写 +3.7EV 曝光补偿 darktable sidecar(补偿被 Adobe 转换剥离的 HDR gain map)
ADOBE_DNG_CONVERTER = "/Applications/Adobe DNG Converter.app/Contents/MacOS/Adobe DNG Converter"
DT_EV_PARAMS = "0000000033b7513ae04f6d4000004842000080c00100000001000000"
DT_BLEND_PARAMS = "gz08eJxjYGBgYAFiCQYYOOHEgAZY0QWAgBGLGANDgz0Ej1Q+dlAx68oBEMbFxwX+AwGIBgCbGCeh"


def _write_dt_sidecar(xmp_path: str) -> None:
    """写入 +3.7EV 曝光补偿 sidecar(darktable exposure 模块 v7, 已实测验证)。"""
    from string import Template
    xmp = Template("""<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:darktable="http://darktable.sf.net/"
    darktable:xmp_version="5"
    darktable:raw_params="0"
    darktable:auto_presets_applied="1"
    darktable:history_end="1"
    darktable:iop_order_version="4">
   <darktable:history>
    <rdf:Seq>
     <rdf:li
      darktable:num="0"
      darktable:operation="exposure"
      darktable:enabled="1"
      darktable:modversion="7"
      darktable:params="$ev_params"
      darktable:multi_name=""
      darktable:multi_name_hand_edited="0"
      darktable:multi_priority="0"
      darktable:blendop_version="14"
      darktable:blendop_params="$blend_params"/>
    </rdf:Seq>
   </darktable:history>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
""").substitute(ev_params=DT_EV_PARAMS, blend_params=DT_BLEND_PARAMS)
    with open(xmp_path, "w", encoding="utf-8") as fh:
        fh.write(xmp)


def dt_prep_tree(target_dir: Path, exif_tool: exiftool.ExifToolHelper) -> None:
    """对 target_dir 下所有 DNG 做 darktable 预处理, 输出到 target_dir/dt_ready(保持子目录结构)。
    已转换过的(输出文件已存在)自动跳过。"""
    if not os.path.exists(ADOBE_DNG_CONVERTER):
        print(f"[dt-prep] 未找到 Adobe DNG Converter, 跳过: {ADOBE_DNG_CONVERTER}")
        return

    out_root = target_dir / "dt_ready"
    dngs = [p for p in sorted(target_dir.rglob("*"))
            if p.suffix.lower() == ".dng" and p.is_file()
            and "dt_ready" not in p.parts and "_no_exif_time" not in str(p)
            and not any(part.endswith(".photoslibrary") for part in p.parts)]
    if not dngs:
        print("[dt-prep] 目标目录中没有 DNG。")
        return

    metas = []
    batch = 50
    for i in range(0, len(dngs), batch):
        chunk = [str(p) for p in dngs[i:i + batch]]
        try:
            metas.extend(exif_tool.get_metadata(chunk))
        except exiftool.exceptions.ExifToolExecuteError:
            # 批内某个文件让 exiftool 整体报错: 退化为逐文件读取, 坏文件跳过
            for p in chunk:
                try:
                    metas.extend(exif_tool.get_metadata([p]))
                except exiftool.exceptions.ExifToolExecuteError:
                    print(f"[dt-prep] 无法读取元数据, 跳过: {p}")
    converted = skipped = nonraw = failed = 0
    for item in metas:
        src = Path(item["SourceFile"])
        rel = src.relative_to(target_dir)
        out_file = out_root / rel  # 保持日期子目录结构
        out_file.parent.mkdir(parents=True, exist_ok=True)
        if out_file.exists():
            skipped += 1
            continue

        def _tag(name):
            if name in item:
                return item[name]
            for key in item:
                if key.endswith(":" + name):
                    return item[key]
            return None

        make = _tag("Make") or ""
        headroom = _tag("HDRHeadroom")
        if "Apple" not in str(make) or headroom in (None, ""):
            nonraw += 1
            continue

        import subprocess as _sp
        r = _sp.run([ADOBE_DNG_CONVERTER, "-c", "-d", str(out_file.parent), str(src)],
                    capture_output=True)
        if r.returncode == 0 and out_file.exists():
            _write_dt_sidecar(str(out_file) + ".xmp")
            converted += 1
            print(f"[dt-prep] ✓ {rel.name} (headroom {headroom:.2f})")
        else:
            failed += 1
            print(f"[dt-prep] ✗ 转换失败: {rel}")

    print(f"\n[dt-prep] 输出目录: {out_root}")
    print(f"[dt-prep] 转换+补偿 {converted} | 跳过(已存在) {skipped} | 非 ProRAW {nonraw} | 失败 {failed}")


def compute_sha256(file_path: str) -> str:
    """计算文件 SHA256 哈希"""
    h = hashlib.sha256()
    with open(file_path, "rb") as f:
        while chunk := f.read(1 << 20):  # 1MB
            h.update(chunk)
    return h.hexdigest()


def unique_destination(path: Path) -> Path:
    """返回一个尚未被占用的路径: x.DNG -> x_1.DNG -> x_2.DNG ...
    shutil.move 遇到已存在的目标会静默覆盖(数据丢失), 所以落盘前必须确认名字空闲。"""
    if not path.exists():
        return path
    n = 1
    while True:
        candidate = path.with_name(f"{path.stem}_{n}{path.suffix}")
        if not candidate.exists():
            return candidate
        n += 1


def _get_tag(item: dict, tag: str):
    """Get tag value, trying both plain name and group-prefixed (e.g. EXIF:DateTimeOriginal)."""
    if tag in item:
        return item[tag]
    for key in item:
        if key.endswith(":" + tag):
            return item[key]
    return None


def get_exif_metadata(exif_tool: exiftool.ExifToolHelper, files: list[str], batch_size: int = 50) -> list[dict]:
    """
    使用 python-exiftool 读取 EXIF + GPS 元数据。
    返回: list[dict] {path, datetime, lat, lon}
    """
    result = []

    for i in range(0, len(files), batch_size):
        batch = files[i : i + batch_size]
        data_list = exif_tool.get_metadata(batch)

        for item in data_list:
            source = item.get("SourceFile")
            if not source:
                continue

            dt_orig = _get_tag(item, "DateTimeOriginal")
            create_date = _get_tag(item, "CreateDate")

            def parse_exif_datetime(dt_str: str) -> datetime | None:
                if not dt_str:
                    return None
                for fmt in ["%Y:%m:%d %H:%M:%S", "%Y-%m-%d %H:%M:%S"]:
                    try:
                        return datetime.strptime(dt_str, fmt)
                    except ValueError:
                        continue
                return None

            dt = parse_exif_datetime(dt_orig)
            if not dt:
                dt = parse_exif_datetime(create_date)

            lat = _get_tag(item, "GPSLatitude")
            lon = _get_tag(item, "GPSLongitude")

            if lat is not None and lon is not None:
                lat = float(lat)
                lon = float(lon)
            else:
                lat = lon = None

            result.append({
                "path": source,
                "datetime": dt,
                "lat": lat,
                "lon": lon,
            })

    return result


_geo_cache: dict[str, str | None] = {}

AMAP_REGEO_URL = "https://restapi.amap.com/v3/geocode/regeo"
TIANDITU_REGEO_URL = "http://api.tianditu.gov.cn/geocoder"


def _strip_admin_suffix(name: str) -> str:
    """去掉省/市/自治区/特别行政区等行政后缀。长后缀在前, 避免 endswith 误伤
    (如 "自治区" 不可被 "区" 截断, "特别行政区" 不可被 "区" 截断)。"""
    for suffix in ("特别行政区", "自治区", "自治州", "地区", "盟", "省", "市"):
        if name.endswith(suffix):
            return name[:-len(suffix)].strip()
    return name.strip()


def _is_country_level(name: str | None, country: str | None = None) -> bool:
    """识别 province 字段其实塞的是国家名(高德/天地图对海域/境外/未覆盖区域
    的兜底行为: city 与 district 都空, province 返回 '中华人民共和国' 等)。
    判定: province 等于 country、或含 '国' 字(共和国/王国/...), 这种值不能当城市用。
    """
    if not isinstance(name, str) or not name:
        return False
    if isinstance(country, str) and country and name == country:
        return True
    # '国' 字兜底: 中华人民共和国/大韩民国/美利坚合众国/泰王国...
    # 普通地级市/省名不含 '国' 字, 安全。
    return "国" in name


def _tianditu_reverse_city(lat: float, lon: float, tk: str, retries: int = 2) -> str | None:
    """
    天地图逆地理编码: 经纬度 -> 地级市名。国家测绘局官方数据, 中国行政区划
    权威, city 字段直接返回地级市(杭州市/福州市...), 且坐标系为 CGCS2000, 与
    照片 WGS-84 差异厘米级, 可无损直传(无需 GCJ-02 转换)。
    坑:
      - 直辖市(北京/上海/天津/重庆) city 返回空串 '', 退到 province。
      - status='0' 表示成功(注意与高德 status='1' 相反)。
      - 个人开发者有 QPS 限制: 连发过快会 msg='该tk已限流', 需限速 + 退避重试。
    """
    post_str = json.dumps({"lon": lon, "lat": lat, "ver": 1}, separators=(",", ":"))
    for attempt in range(retries + 1):
        try:
            resp = requests.get(
                TIANDITU_REGEO_URL,
                params={"postStr": post_str, "type": "geocode", "tk": tk},
                timeout=10,
            )
            data = resp.json()
        except Exception:
            return None

        # 限流: 退避后重试
        if "限流" in (data.get("msg") or ""):
            if attempt < retries:
                time.sleep(0.5)
                continue
            return None

        # status='0' = 成功
        if str(data.get("status")) != "0":
            return None

        comp = data.get("result", {}).get("addressComponent", {})
        if not isinstance(comp, dict):
            return None

        city = comp.get("city")
        province = comp.get("province")
        country = comp.get("country")

        # 直辖市/省直辖县: city 为空串, 退到 province
        if isinstance(city, str) and city:
            return _strip_admin_suffix(city)
        # 海域/境外/未覆盖区域: province 兜底为国家名, 不能当城市用, 退回 None。
        if _is_country_level(province, country):
            return None
        if isinstance(province, str) and province:
            return _strip_admin_suffix(province)
        return None

    return None


def _amap_reverse_city(lat: float, lon: float, amap_key: str) -> str | None:
    """
    高德逆地理编码: 经纬度 -> 地级市名。国内地级市准确。
    坑:
      - location 参数是 "经度,纬度"(lon 在前), 与 Nominatim 的 lat,lon 相反。
      - 照片 GPS 通常是 WGS-84, 高德期望 GCJ-02; 但归档粒度为"城市", 国内
        WGS84→GCJ02 偏差通常数百米、不会跨城, 故直接传原始坐标(需精确可再加转换)。
      - 直辖市(北京/上海/天津/重庆)及部分省直辖县级市, city 字段返回空数组 [],
        此时退到 province。
    """
    try:
        resp = requests.get(
            AMAP_REGEO_URL,
            params={
                "location": f"{lon},{lat}",   # 经度在前
                "key": amap_key,
                "output": "json",
                "extensions": "base",
            },
            timeout=10,
        )
        data = resp.json()
    except Exception:
        return None

    if str(data.get("status")) != "1":
        return None

    comp = data.get("regeocode", {}).get("addressComponent", {})
    if not isinstance(comp, dict):
        return None

    city = comp.get("city")
    province = comp.get("province")
    country = comp.get("country")

    # city 为空列表/空串: 直辖市或省直辖县, 退到 province
    if isinstance(city, list) or not city:
        # 海域/境外/未覆盖区域: province 兜底为国家名(如 '中华人民共和国'),
        # 不能当城市用, 退回 None(归档时只保留日期)。
        if _is_country_level(province, country):
            return None
        if isinstance(province, str) and province:
            return _strip_admin_suffix(province)
        return None
    if isinstance(city, str):
        return _strip_admin_suffix(city)
    return None


def _nominatim_reverse_city(lat: float, lon: float, geocoder: Nominatim) -> str | None:
    """Nominatim 兜底: 国内通常只能取到区/省, 拿不到地级市。"""
    try:
        location = geocoder.reverse(f"{lat},{lon}", language="zh")
        if location is None:
            return None
        address = location.raw.get("address", {})

        # Nominatim 对中国常把区/县塞进 city 字段; 地级市字段(state_district/
        # region)极不稳定。按优先级取, 再决定是否回退到省。
        raw_city = (
            address.get("city") or
            address.get("state_district") or
            address.get("region") or
            address.get("county") or
            address.get("town") or
            address.get("village") or
            address.get("municipality") or
            address.get("name")
        )
        if not raw_city:
            return None

        if raw_city.endswith(("区", "县", "旗")):
            # 取到区/县(非城市): 退到省, 好过吐区名
            if address.get("state"):
                return _strip_admin_suffix(address["state"])
            return raw_city  # 彻底无省信息, 只能保留区名
        return _strip_admin_suffix(raw_city)

    except (GeocoderServiceError, GeocoderUnavailable, Exception):
        return None


def reverse_geocode_city(
    lat: float,
    lon: float,
    geocoder: Nominatim | None = None,
    amap_key: str | None = None,
    tianditu_key: str | None = None,
) -> str | None:
    """
    反向地理编码: 经纬度 -> 城市名, 结果缓存到 _geo_cache。
    容灾链(按 key 是否提供, 前者返回 None 自动 fallback 到后者):
      1. 高德(国内地级市准确, 需 GCJ-02; 城市粒度下 WGS-84 直传不跨城)
      2. 天地图(国家测绘局, 中国地级市权威, 坐标系与照片 WGS-84 兼容)
      3. Nominatim(国内仅能取到区/省, 拿不到地级市)
    """
    key = f"{round(lat, 4)},{round(lon, 4)}"
    if key in _geo_cache:
        return _geo_cache[key]

    city = None
    # 容灾链: 高德 -> 天地图 -> Nominatim, 前者返回 None(限流/网络/key失效)自动 fallback
    if amap_key:
        city = _amap_reverse_city(lat, lon, amap_key)
    if city is None and tianditu_key:
        city = _tianditu_reverse_city(lat, lon, tianditu_key)
    if city is None and geocoder is not None:
        city = _nominatim_reverse_city(lat, lon, geocoder)

    _geo_cache[key] = city
    return city


_GEO_PROXY: str | None = None


def _no_proxy_for_geo() -> None:
    """高德/天地图必须直连: .zshrc 导出的代理(HTTPS_PROXY=127.0.0.1:8080 /
    https_proxy=socks5://127.0.0.1:1081)把每个地理编码请求从 0.12s 拖到 2.2s
    (18x), 批量反查等于瘫痪。剥掉代理环境变量让 requests 直连。
    但 openstreetmap.org(墙内被 DNS 污染, 直连必挂)必须单独走代理,
    所以剥之前先把代理地址存进 _GEO_PROXY, 只给 Nominatim 用。
    (2026-11-23 实测: 直连 restapi.amap.com 0.12s, 走代理 2.2s)"""
    global _GEO_PROXY
    _GEO_PROXY = (os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
                  or os.environ.get("HTTP_PROXY") or os.environ.get("http_proxy"))
    for k in list(os.environ):
        if k.lower() in {"http_proxy", "https_proxy", "all_proxy",
                         "ftp_proxy", "socks_proxy"}:
            os.environ.pop(k, None)
    os.environ["NO_PROXY"] = "*"
    os.environ["no_proxy"] = "*"


def _force_ipv4() -> None:
    """阿里云 IPv6 偶发黑洞(SYN_SENT 卡死), requests 不做 happy-eyeballs,
    第一个 IPv6 地址要等满 timeout(10s) 才换下一个。IPv4 稳定 0.12s。"""
    import socket as _s
    _orig = _s.getaddrinfo
    def _v4(host, port, family=0, type=0, proto=0, flags=0):
        res = _orig(host, port, family, type, proto, flags)
        v4 = [r for r in res if r[0] == _s.AF_INET]
        return v4 or res
    _s.getaddrinfo = _v4


def sort_photos_by_date_city_v3(source_dir: str, target_dir: str, dry_run: bool = False, copy_mode: bool = False, dt_prep: bool = False, infer_city_hours: float | None = None):
    """
    主函数：按日期+地点归档 + 去重（支持 dry-run）。
    重复文件放入: Duplicates/YYYY/YYYY-MM-DD_<City>#dup/
    copy_mode=True 时复制而非移动（用于只读源目录, 如 Photos 图库 originals/）。
    dt_prep=True 时归档后自动把目标目录中的 ProRAW DNG 转换为 darktable 可读格式(+3.7EV sidecar)。
    infer_city_hours=N 时, 无 GPS 照片用 ±N 小时内有 GPS 照片的城市反推(城市需一致, 否则不加)。
    """
    source_path = Path(source_dir)
    target_path = Path(target_dir)

    # 地理编码(高德/天地图)一律直连, 不走本机代理; 且强制 IPv4(IPv6 偶发黑洞)
    _no_proxy_for_geo()
    _force_ipv4()

    if not source_path.is_dir():
        raise ValueError(f"源目录不存在: {source_dir}")

    if not dry_run:
        target_path.mkdir(parents=True, exist_ok=True)

    photo_exts = {
        # 图片
        ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp",
        ".heic", ".heif", ".gif", ".bmp", ".dng",
        # 视频
        ".mov", ".mp4", ".avi", ".mkv", ".3gp",
    }
    photo_files = [
        str(p) for p in source_path.rglob("*")
        if p.suffix.lower() in photo_exts and p.is_file()
    ]

    if not photo_files:
        print("未找到任何照片文件。")
        return

    # Check exiftool binary is available
    from shutil import which as which_exe
    if not which_exe('exiftool'):
        print('[错误] 未找到 exiftool，请先安装: brew install exiftool')
        sys.exit(1)

    # 初始化 ExifTool
    exif_tool = exiftool.ExifToolHelper()
    print(f"正在读取 {len(photo_files)} 个文件的 EXIF 元数据...")
    meta_list = get_exif_metadata(exif_tool, photo_files)

    # 地理编码容灾链: 高德 -> 天地图 -> Nominatim
    tianditu_key = os.environ.get("TIANDITU_KEY")
    amap_key = os.environ.get("AMAP_KEY")
    # Nominatim 一律走代理(openstreetmap.org 墙内 DNS 被污染, 直连必挂); 高德/天地图直连
    geo_proxies = {"http": _GEO_PROXY, "https": _GEO_PROXY} if _GEO_PROXY else None
    geocoder = Nominatim(user_agent="photo-sort-script", proxies=geo_proxies)
    providers = []
    if amap_key:
        providers.append("高德")
    if tianditu_key:
        providers.append("天地图")
    if providers:
        chain = " -> ".join(providers) + " -> Nominatim(经代理)"
        print(f"地理编码容灾链: {chain}")
    else:
        print("[提示] 未设置 AMAP_KEY/TIANDITU_KEY, 回退到 Nominatim(经代理, 国内仅能取到区/省)。")

    # 哈希表: hash -> 第一个文件路径
    hash_to_first = {}

    # --- 预处理: 先给所有有 GPS 的照片反查城市, 建 时间戳->城市 时间线 ---
    gps_cities: dict[str, str | None] = {}
    timeline: list[tuple[datetime, str]] = []
    n_geo = 0
    for meta in meta_list:
        if meta["lat"] is not None and meta["datetime"] is not None:
            city = reverse_geocode_city(meta["lat"], meta["lon"], geocoder, amap_key, tianditu_key)
            # 限速: 按首选 provider 节流, 避免 QPS 限流(高德约 0.2s, 天地图 0.3s, Nominatim 1s)
            if amap_key:
                time.sleep(0.2)
            elif tianditu_key:
                time.sleep(0.3)
            else:
                time.sleep(1)
            gps_cities[meta["path"]] = city
            if city:
                timeline.append((meta["datetime"], city))
                n_geo += 1
    timeline.sort(key=lambda x: x[0])
    print(f"GPS 照片城市反查: {n_geo} 张成功(时间线 {len(timeline)} 点)")

    inferred = 0

    processed = 0
    skipped_no_time = 0
    duplicates = 0
    name_conflicts = 0
    action = shutil.copy2 if copy_mode else shutil.move

    total_photos = len(meta_list)
    for idx, meta in enumerate(meta_list):
        path = meta["path"]
        dt = meta["datetime"]
        lat = meta["lat"]
        lon = meta["lon"]

        # Progress hint every 50 photos
        if total_photos > 100 and (idx + 1) % 50 == 0:
            print("[{}/{}] ...".format(idx + 1, total_photos))

        if dt is None:
            skipped_no_time += 1
            print(f"[跳过] 无拍摄时间: {path}")
            continue

        date_str = dt.strftime("%Y-%m-%d")
        year_str = dt.strftime("%Y")

        city = gps_cities.get(path)
        if city is None and infer_city_hours and timeline:
            lo = dt - timedelta(hours=infer_city_hours)
            hi = dt + timedelta(hours=infer_city_hours)
            nearby = [c for t, c in timeline if lo <= t <= hi]
            if nearby and len(set(nearby)) == 1:
                city = nearby[0]
                inferred += 1

        if city:
            city = city.strip().replace(" ", "_")
            folder_name = f"{year_str}/{date_str}_{city}"
        else:
            folder_name = f"{year_str}/{date_str}"

        # 计算哈希
        file_hash = compute_sha256(path)

        dest_dir = target_path / folder_name
        dup_dir = target_path / "Duplicates" / f"{folder_name}#dup"

        if not dry_run:
            dest_dir.mkdir(parents=True, exist_ok=True)
            if file_hash in hash_to_first:
                dup_dir.mkdir(parents=True, exist_ok=True)

        dest_file = dest_dir / Path(path).name
        mode_tag = " (dry-run)" if dry_run else ""

        if Path(path) == dest_file:
            # 源文件已经在目标位置(源目录=目标目录 / 重复运行), 不动它
            hash_to_first.setdefault(file_hash, str(dest_file))
            continue

        if file_hash in hash_to_first:
            # 内容重复(SHA256 相同): 源文件保留到 Duplicates/, 不覆盖任何已有文件
            duplicates += 1
            dup_file = unique_destination(dup_dir / Path(path).name)
            print(f"[重复{mode_tag}] {path} -> 会放入 {dup_file}")
            if not dry_run:
                dup_dir.mkdir(parents=True, exist_ok=True)
                action(path, dup_file)
            print(f"  原始文件: {hash_to_first[file_hash]}")
        elif not dest_file.exists():
            # 首次出现，正常归档
            hash_to_first[file_hash] = str(dest_file)
            print(f"[归档{mode_tag}] {path} -> 会放入 {dest_file}")
            if not dry_run:
                action(path, dest_file)
            processed += 1
        else:
            # 目标目录已有同名文件: 必须看 checksum 再决定, 且两边都要保留
            existing_hash = compute_sha256(str(dest_file))
            dup_file = unique_destination(dup_dir / Path(path).name)
            if existing_hash == file_hash:
                # 同名且内容相同 -> 真正的重复
                duplicates += 1
                print(f"[重复{mode_tag}] {path} -> {dest_file} 已是相同内容, 副本放入 {dup_file}")
                hash_to_first[file_hash] = str(dest_file)
            else:
                # 同名但内容不同 -> 保留目标文件原样, 源文件改名存到 Duplicates/, 不覆盖不删除
                name_conflicts += 1
                print(f"[重名但内容不同{mode_tag}] {path}")
                print(f"  目标 {dest_file} 内容不同 -> 原样保留; 源文件放入 {dup_file}")
                hash_to_first[file_hash] = str(dup_file)
            if not dry_run:
                dup_dir.mkdir(parents=True, exist_ok=True)
                action(path, dup_file)

    print(f"\n完成:")
    print(f"  归档 {processed} 张（首次出现）")
    print(f"  重复 {duplicates} 张 (SHA256) + {name_conflicts} 张 (重名冲突) -> Duplicates/")
    print(f"  跳过 {skipped_no_time} 张（无时间信息）")
    if infer_city_hours:
        print(f"  城市反推 {inferred} 张（±{infer_city_hours}h 内 GPS 照片城市一致）")
    if dry_run:
        print("\n[dry-run 模式] 未实际移动文件。")
    elif copy_mode:
        print("\n[copy 模式] 源文件已保留在原位。")

    if dt_prep:
        dt_prep_tree(target_path, exif_tool)


def main():
    if len(sys.argv) < 3:
        print("用法:")
        print("  python3 <脚本名> <源目录> <目标目录> [--dry-run] [--copy]")
        print("示例:")
        print("  python3 <脚本名> ~/Pictures/Unsorted ~/Pictures/Sorted --dry-run")
        print("  python3 <脚本名> ~/Pictures/Unsorted ~/Pictures/Sorted")
        print("  python3 <脚本名> <Photos图库>/originals ~/Pictures/Sorted --copy --dry-run")
        print("  python3 <脚本名> <目标目录> <目标目录> --dt-prep   # 仅对已有归档跑 darktable 预处理")
        sys.exit(1)

    source_dir = sys.argv[1]
    target_dir = sys.argv[2]
    dry_run = "--dry-run" in sys.argv[3:]
    copy_mode = "--copy" in sys.argv[3:]
    dt_prep = "--dt-prep" in sys.argv[3:]
    # --infer-city [小时]: 带可选数值, 默认 12
    infer_city_hours = None
    rest = sys.argv[3:]
    if "--infer-city" in rest:
        idx = rest.index("--infer-city")
        infer_city_hours = 12.0
        if idx + 1 < len(rest) and not rest[idx + 1].startswith("--"):
            infer_city_hours = float(rest[idx + 1])

    # 护栏: 源=目标 且 --dt-prep => 只跑 darktable 预处理, 不动归档结构
    if dt_prep and os.path.abspath(source_dir) == os.path.abspath(target_dir):
        from shutil import which as which_exe
        if not which_exe('exiftool'):
            print('[错误] 未找到 exiftool，请先安装: brew install exiftool')
            sys.exit(1)
        et = exiftool.ExifToolHelper()
        dt_prep_tree(Path(target_dir), et)
        return

    sort_photos_by_date_city_v3(source_dir, target_dir, dry_run=dry_run, copy_mode=copy_mode, dt_prep=dt_prep, infer_city_hours=infer_city_hours)


if __name__ == "__main__":
    main()