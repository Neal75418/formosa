#!/usr/bin/env python3
"""西門町地圖規劃：從 OpenStreetMap 抓真實街道與建築，轉正、壓縮成遊戲座標，輸出版面資料、統計與規劃圖

地圖資料 © OpenStreetMap contributors，ODbL 授權（https://www.openstreetmap.org/copyright）。
- 圖片是「Produced Work」：保留標註即可
- 換算後的資料（遊戲讀的 assets/levels/ximending_osm.ron，以及 --out 資料夾裡的 ximending_layout.json）是
  「衍生資料庫」：遊戲一旦公開散布，這份資料（含之後的手動修改）必須依 ODbL 提供，所以它與自創內容
  （店名、招牌等）要分檔存放，並保存當次使用的 .osm 快照

用法：
    python3 tools/map/ximending_osm.py --out <資料夾>                  # 從 OSM 官方 API 下載一次
    python3 tools/map/ximending_osm.py --out <資料夾> --osm <檔案>       # 用已下載的資料（.osm 或 .osm.xz）
    --png   用 Chrome 無頭模式把 SVG 轉成 PNG（字型用 repo 內的 Noto Sans TC）
    --ron <檔案>   另外輸出遊戲讀的 OSM 衍生資料檔（assets/levels/ximending_osm.ron）
    --snapshot <檔案.osm.xz>   把這次用的 .osm 去掉貢獻者帳號資訊後壓成 xz 另存（存進 repo 用）

遊戲用的資料檔要能重現：快照存在 tools/map/data/，檔名帶下載日期；重新產生時用
    python3 tools/map/ximending_osm.py --out <資料夾> --osm tools/map/data/<快照>.osm.xz --ron assets/levels/ximending_osm.ron

座標慣例與遊戲一致：+X 東、+Z 南；原點＝漢中街中心 × 峨嵋街中心。
"""

import argparse
import json
import lzma
import math
import os
import shutil
import statistics
import subprocess
import urllib.request

try:
    # 有裝 defusedxml 就用它（擋實體爆炸之類的惡意 XML）；資料預設來自 OSM 官方 API，沒裝時退回標準庫
    import defusedxml.ElementTree as ET
except ImportError:
    import xml.etree.ElementTree as ET

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FONT = os.path.join(REPO, "assets", "fonts", "NotoSansTC-Medium.otf")

# OSM 官方 API 的 bbox（minlon, minlat, maxlon, maxlat）；涵蓋康定路–中華路 × 開封街–內江街一帶
OSM_BBOX = (121.5020, 25.0410, 121.5100, 25.0470)
OSM_URL = "https://api.openstreetmap.org/api/0.6/map?bbox={},{},{},{}"
LAT0, LON0 = 25.0435, 121.5060  # 投影原點（任意，之後會平移到漢中街×峨嵋街）
GRID_ROTATION_DEG = -14.2  # 西門町的街道格子斜約 14°，轉正後東西向街＝X 軸
BLOCK_SCALE = 0.6  # 街廓長度壓到 6 成；路寬不壓縮
# 主格子：名稱 → (方向, 轉正後真實中線的初估位置, 量路寬時往兩側找立面的最遠距離)
#   搜尋範圍約為預期半寬的 1.5 倍：太大會把公園、空地旁的取樣當成「寬路」
STREETS = {
    "康定路": ("ns", -333, 25), "昆明街": ("ns", -101, 25), "西寧南路": ("ns", 16, 25),
    "漢中街": ("ns", 124, 25), "中華路": ("ns", 267, 50),
    "漢口街": ("ew", -252, 25), "武昌街": ("ew", -153, 25), "峨嵋街": ("ew", -25, 25), "成都路": ("ew", 82, 25),
}
OSM_NAMES = {  # 比對 OSM 道路名稱（含一段／二段與「峨眉」寫法）
    "康定路": {"康定路"}, "昆明街": {"昆明街"}, "西寧南路": {"西寧南路"}, "漢中街": {"漢中街"},
    "中華路": {"中華路一段"}, "漢口街": {"漢口街一段", "漢口街二段"}, "武昌街": {"武昌街一段", "武昌街二段"},
    "峨嵋街": {"峨眉街", "峨嵋街"}, "成都路": {"成都路"},
}
OUTER_ROW = {"west": 40, "east": 45, "north": 40}  # 外圍道路對面那一排房子的真實進深
SOUTH_EDGE_REAL = 185  # 南界：紅樓後方（真實 Z）

# 路段：(路名, 起點, 終點, 類型)
#   起訖：邊界 "N"/"S"/"W"/"E"、交叉路名（停在該路的路緣；路口路面歸交叉的車道）、("real", 真實座標) 切點
#   類型：road＝車道、pedestrian＝徒步街
SEGMENTS = [
    ("康定路", "N", "S", "road"),
    ("昆明街", "N", "S", "road"),
    ("西寧南路", "N", "漢口街", "road"),
    ("西寧南路", "漢口街", "S", "road"),
    ("漢中街", "N", "漢口街", "road"),
    ("漢中街", "漢口街", "峨嵋街", "pedestrian"),  # 峨嵋街以南是斜向徒步廣場（6 號出口）
    ("中華路", "N", "S", "road"),
    ("漢口街", "W", "E", "road"),
    ("武昌街", "W", "康定路", "road"),
    ("武昌街", "康定路", "中華路", "pedestrian"),
    ("武昌街", "中華路", "E", "road"),
    ("峨嵋街", "W", "西寧南路", "road"),
    ("峨嵋街", "西寧南路", "中華路", "pedestrian"),
    ("成都路", "W", ("real", 177.0), "road"),  # 6 號出口廣場穿越處以西：往西單行
    ("成都路", ("real", 177.0), "E", "road"),  # 以東：有分隔島的雙向
]

LANDMARK_WAYS = {
    "西門紅樓": "西門紅樓", "台北天后宮": "台北天后宮", "萬年大樓": "萬年商業大樓", "誠品生活": "誠品生活",
    "獅子林": "獅子林商業大樓", "電影公園": "臺北市電影主題公園", "in89": "in89豪華數位影城", "西門町派出所": "西門町派出所",
    "峨嵋停車場": "峨眉停車場",
}
LANDMARK_POIS = {
    "捷運1號出口": "西門捷運站1號出口", "捷運2號出口": "西門捷運站2號出口", "捷運3號出口": "西門捷運站3號出口",
    "捷運4號出口": "西門捷運站4號出口", "捷運5號出口": "西門捷運站5號出口", "捷運6號出口": "西門捷運站6號出口",
    "6號彩虹": "6號彩虹/Rainbow Six", "國賓大戲院": "國賓大戲院", "真善美劇院": "真善美劇院", "刺青店（大龍）": "大龍紋身刺青",
}
ATTRIBUTION = "地圖資料 © OpenStreetMap contributors（ODbL）"
DIAGONAL_WAY = "w227827178"  # OSM 的漢中街：過了峨嵋街以後斜著接到成都路
DIAGONAL_ID = "漢中街斜段"
DIAGONAL_STEP = 6.0  # 斜段每一列的高：45° 的斜線一階兩邊都約 6 m，是一間街屋最小的面寬
DIAGONAL_SAMPLE = 0.01  # 算斜段路面時沿折線取樣的間距


def to_local(lat, lon):
    """經緯度 → 轉正後的真實公尺座標（+X 東、+Z 南）"""
    x = (lon - LON0) * 111320 * math.cos(math.radians(LAT0))
    z = -(lat - LAT0) * 110574
    th = math.radians(GRID_ROTATION_DEG)
    return (x * math.cos(th) - z * math.sin(th), x * math.sin(th) + z * math.cos(th))


def on_ground(tags):
    """排除地下（西門地下街等）與只有屋頂的結構"""
    try:
        layer = float(tags.get("layer", "0"))
    except ValueError:
        layer = 0.0
    return layer >= 0 and tags.get("location") != "underground" and tags.get("building") != "roof"


def assemble_rings(parts):
    """multipolygon 的外框可能由多條 way 首尾相接組成：接成閉合環；接不起來的回報警告"""
    rings, open_parts = [], [list(p) for p in parts]
    while open_parts:
        ring = open_parts.pop()
        changed = True
        while ring[0] != ring[-1] and changed:
            changed = False
            for i, p in enumerate(open_parts):
                if p[0] == ring[-1]:
                    ring += p[1:]
                elif p[-1] == ring[-1]:
                    ring += p[-2::-1]
                elif p[-1] == ring[0]:
                    ring = p[:-1] + ring
                elif p[0] == ring[0]:
                    ring = p[:0:-1] + ring
                else:
                    continue
                open_parts.pop(i)
                changed = True
                break
        if ring[0] != ring[-1]:
            print(f"⚠️ multipolygon 外框接不成閉合環（{len(ring)} 點），仍以開放折線處理")
        rings.append(ring)
    return rings


def parse_osm(path):
    """讀 .osm 或 xz 壓縮的 .osm.xz"""
    if path.endswith(".xz"):
        with lzma.open(path) as f:
            return ET.parse(f)
    return ET.parse(path)


def write_snapshot(src, dest):
    """存進 repo 的快照：去掉每個節點、路、關聯上的貢獻者帳號資訊（user、uid、changeset；換算用不到），壓成 xz"""
    tree = parse_osm(src)
    for element in tree.getroot():
        for key in ("user", "uid", "changeset"):
            element.attrib.pop(key, None)
    with lzma.open(dest, "wb", preset=9) as f:
        tree.write(f, encoding="utf-8", xml_declaration=True)


def load_osm(path):
    root = parse_osm(path).getroot()
    latest = {"node": None, "way": None, "relation": None}
    nodes, pois, signals = {}, [], []
    for n in root.iter("node"):
        p = to_local(float(n.get("lat")), float(n.get("lon")))
        nodes[n.get("id")] = p
        latest["node"] = max(filter(None, [latest["node"], n.get("timestamp")]), default=None)
        tags = {t.get("k"): t.get("v") for t in n.iter("tag")}
        if "name" in tags:
            pois.append((tags, p))
        if tags.get("highway") == "traffic_signals":
            signals.append((p, tags))
    ways, way_pts = [], {}
    for w in root.iter("way"):
        latest["way"] = max(filter(None, [latest["way"], w.get("timestamp")]), default=None)
        tags = {t.get("k"): t.get("v") for t in w.iter("tag")}
        tags["@id"] = "w" + w.get("id")
        pts = [nodes[nd.get("ref")] for nd in w.iter("nd") if nd.get("ref") in nodes]
        way_pts[w.get("id")] = pts
        if pts:
            ways.append((tags, pts))
    buildings = [(t, p) for t, p in ways if "building" in t and on_ground(t) and len(p) > 2]
    for r in root.iter("relation"):
        latest["relation"] = max(filter(None, [latest["relation"], r.get("timestamp")]), default=None)
        tags = {t.get("k"): t.get("v") for t in r.iter("tag")}
        tags["@id"] = "r" + r.get("id")
        if tags.get("type") == "multipolygon" and "building" in tags and on_ground(tags):
            outers = [way_pts.get(m.get("ref"), []) for m in r.iter("member") if m.get("type") == "way" and m.get("role") == "outer"]
            for ring in assemble_rings([o for o in outers if len(o) > 1]):
                if len(ring) > 2:
                    buildings.append((tags, ring))
    meta = {"generator": root.get("generator"), "latest_edit": latest, "file": os.path.basename(path),
            "file_mtime": os.path.getmtime(path)}
    return meta, pois, ways, buildings, signals


def line_intervals(poly, axis, v):
    """多邊形與直線（axis=1：z=v；axis=0：x=v）的交集，回傳另一軸上的區間"""
    o = 1 - axis
    xs = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        if (a[axis] - v) * (b[axis] - v) < 0:
            t = (v - a[axis]) / (b[axis] - a[axis])
            xs.append(a[o] + t * (b[o] - a[o]))
    xs.sort()
    return [(xs[i], xs[i + 1]) for i in range(0, len(xs) - 1, 2)]


def facade_samples(buildings, center, axis_along, lo, hi, search):
    out = []
    v = lo
    while v <= hi:
        west = east = None
        for _, poly in buildings:
            for a, b in line_intervals(poly, axis_along, v):
                if b <= center and center - b < search:
                    west = b if west is None else max(west, b)
                if a >= center and a - center < search:
                    east = a if east is None else min(east, a)
        if west is not None and east is not None:
            out.append((east - west, (east + west) / 2))
        v += 4
    return sorted(out)


def measure_street(name, buildings, center, axis_along, lo, hi, search):
    """沿路每 4 m 取樣兩側最近的建築立面

    - 寬度：第 25 百分位（OSM 缺漏會讓個別取樣偏寬，取低分位避開），四捨五入到 0.5 m
    - 中心：最窄一半取樣的立面中點中位數（只有一側抓到近處建築的取樣，中點會被遠處建築帶偏）
    - 量兩輪：第二輪以第一輪的中心重新取樣
    """
    for _ in range(2):
        s = facade_samples(buildings, center, axis_along, lo, hi, search)
        if not s:
            raise ValueError(f"量不到 {name} 的路寬：搜尋範圍 {search} m 內兩側都沒有建築")
        center = statistics.median(m for _, m in s[: max(1, len(s) // 2)])
    widths = [w for w, _ in s]
    pct = lambda q: widths[min(len(widths) - 1, int(q * len(widths)))]
    if pct(0.25) - pct(0.10) > 3:
        print(f"⚠️ {name} 路寬取樣分散（P10 {pct(0.10):.1f}、P25 {pct(0.25):.1f}），請人工確認")
    if len(s) < 20:
        print(f"⚠️ {name} 路寬有效取樣只有 {len(s)} 個（兩側都抓到建築的位置太少），請人工確認")
    return {"width": round(pct(0.25) * 2) / 2, "center": center, "samples": len(s),
            "p10": round(pct(0.10), 1), "p25": round(pct(0.25), 1), "p50": round(pct(0.50), 1)}


def axis_mapper(streets, lo_edge, hi_edge, origin):
    """真實座標 → 遊戲座標：路寬帶內比例 1、街廓與外側比例 BLOCK_SCALE，原點平移到 origin 那條路

    限制：比例 1 套在整條路寬帶上，即使該路段在某段距離並不存在（例如紅樓所在的漢中街以南），
    那一帶會比 BLOCK_SCALE 稍寬，這是可接受的變形
    """
    pts = [lo_edge] + [e for _, c, w in streets for e in (c - w / 2, c + w / 2)] + [hi_edge]
    assert all(pts[i] < pts[i + 1] for i in range(len(pts) - 1)), f"道路區段重疊或未排序：{pts}"

    def raw(v):
        if v < pts[0]:
            return (v - pts[0]) * BLOCK_SCALE
        y = 0.0
        for i in range(1, len(pts)):
            a, b = pts[i - 1], pts[i]
            s = 1.0 if i % 2 == 0 else BLOCK_SCALE
            if v <= b:
                return y + (v - a) * s
            y += (b - a) * s
        return y + (v - pts[-1]) * BLOCK_SCALE

    o = raw(dict((n, c) for n, c, _ in streets)[origin])
    return (lambda v: raw(v) - o), (raw(pts[0]) - o, raw(pts[-1]) - o)


def polygon_area(p):
    return abs(sum(p[i][0] * p[(i + 1) % len(p)][1] - p[(i + 1) % len(p)][0] * p[i][1] for i in range(len(p)))) / 2


def oneway_in_range(name, ways, axis, center, half_width, r0, r1):
    """路段範圍內 OSM 的單行標註，依長度加權：None（雙向）、"+"／"-"（往 +軸／−軸單行）

    - 只算路名本身（含一段／二段）、範圍 [r0, r1] 內、離路中線 半寬＋15 m 以內的部分；徒步道路不算
    - 沒有單行標註的長度 ≥ 一半 → 雙向；兩個方向都 ≥ 有向長度的 25% → 有分隔島的雙向
    """
    lo, hi = min(r0, r1), max(r0, r1)
    length = {"both": 0.0, "+": 0.0, "-": 0.0}
    o = 1 - axis
    for t, pts in ways:
        if t.get("name") not in OSM_NAMES[name] or not t.get("highway") or t.get("highway") == "pedestrian":
            continue
        ow = t.get("oneway")
        for a, b in zip(pts, pts[1:]):
            if abs((a[o] + b[o]) / 2 - center) > half_width + 15:
                continue
            seg_lo, seg_hi = sorted((a[axis], b[axis]))
            inside = max(0.0, min(seg_hi, hi) - max(seg_lo, lo))
            if inside <= 0:
                continue
            if ow in ("yes", "-1"):
                d = b[axis] - a[axis]
                d = -d if ow == "-1" else d
                length["+" if d > 0 else "-"] += inside
            else:
                length["both"] += inside
    total = sum(length.values())
    directed = length["+"] + length["-"]
    if total == 0 or length["both"] >= 0.5 * total or min(length["+"], length["-"]) >= 0.25 * directed:
        return None
    return "+" if length["+"] > length["-"] else "-"


def build_layout(meta, pois, ways, buildings, signals):
    measured = {}
    for name, (orient, c, search) in STREETS.items():
        if orient == "ns":
            measured[name] = measure_street(name, buildings, c, 1, -245, 75, search)
        else:
            measured[name] = measure_street(name, buildings, c, 0, -325, 260, search)
    ns3 = sorted([(n, m["center"], m["width"]) for n, m in measured.items() if STREETS[n][0] == "ns"], key=lambda r: r[1])
    ew3 = sorted([(n, m["center"], m["width"]) for n, m in measured.items() if STREETS[n][0] == "ew"], key=lambda r: r[1])
    west_edge = ns3[0][1] - ns3[0][2] / 2 - OUTER_ROW["west"]
    east_edge = ns3[-1][1] + ns3[-1][2] / 2 + OUTER_ROW["east"]
    north_edge = ew3[0][1] - ew3[0][2] / 2 - OUTER_ROW["north"]
    fx, (gx0, gx1) = axis_mapper(ns3, west_edge, east_edge, "漢中街")
    fz, (gz0, gz1) = axis_mapper(ew3, north_edge, SOUTH_EDGE_REAL, "峨嵋街")
    game = lambda p: (fx(p[0]), fz(p[1]))
    real = {n: c for n, c, _ in ns3 + ew3}
    width = {n: w for n, _, w in ns3 + ew3}
    bounds_real = {"N": north_edge, "S": SOUTH_EDGE_REAL, "W": west_edge, "E": east_edge}

    def endpoint(token, toward_positive):
        """路段端點的真實座標：邊界、交叉路的路緣、或真實座標切點"""
        if isinstance(token, tuple):
            return token[1]
        if token in bounds_real:
            return bounds_real[token]
        return real[token] + (width[token] / 2 if toward_positive else -width[token] / 2)

    segments = []
    for name, a, b, kind in SEGMENTS:
        axis = 1 if STREETS[name][0] == "ns" else 0  # 沿哪一軸延伸（1＝Z）
        r0 = endpoint(a, True)
        r1 = endpoint(b, False)
        f = fz if axis == 1 else fx
        seg = {"name": name, "axis": "z" if axis == 1 else "x", "from": f(r0), "to": f(r1), "width": width[name], "kind": kind,
               "ends": [a if isinstance(a, str) else None, b if isinstance(b, str) else None],
               "oneway": oneway_in_range(name, ways, axis, real[name], width[name] / 2, r0, r1) if kind == "road" else None}
        seg["x" if axis == 1 else "z"] = (fx if axis == 1 else fz)(real[name])
        segments.append(seg)
    signals_out = classify_signals(signals, segments, fx, fz, (gx0, gx1, gz0, gz1), crossing_lines(ways, game))
    plazas = plaza_areas(ways, game, (gx0, gx1, gz0, gz1))
    diagonal = diagonal_steps(ways, game, segments)
    if diagonal:
        plazas.append(diagonal)
    layout = {
        "attribution": ATTRIBUTION,
        "source": meta,
        "bounds": {"min_x": gx0, "max_x": gx1, "min_z": gz0, "max_z": gz1},
        "segments": segments,
        "signals": signals_out,
        "plazas": plazas,
        "landmarks": {},
    }
    for label, osm_name in LANDMARK_WAYS.items():
        # 同名的 way 可能不只一個（例如天后宮另有 landuse），優先取有 building 標籤的
        cands = sorted(((t, p) for t, p in ways if t.get("name") == osm_name and "highway" not in t), key=lambda tp: "building" not in tp[0])
        if not cands:
            print(f"⚠️ 找不到地標 {label}（{osm_name}）")
            continue
        g = [game(q) for q in cands[0][1]]
        xs, zs = [q[0] for q in g], [q[1] for q in g]
        layout["landmarks"][label] = {"rect": [min(xs), max(xs), min(zs), max(zs)], "levels": cands[0][0].get("building:levels")}
    for label, osm_name in LANDMARK_POIS.items():
        hit = next((p for t, p in pois if t.get("name") == osm_name), None)
        if hit is None:
            print(f"⚠️ 找不到地標 {label}（{osm_name}）")
            continue
        layout["landmarks"][label] = {"point": list(game(hit))}
    stats = compute_stats(buildings, ns3, ew3, segments)
    # 錨點候選：邊界內的輪廓，外接矩形兩邊往下取 3 m 倍數後都 ≥ 6 m（裁路前的上限；更窄的交給沿街補滿）
    inside, kept = 0, 0
    outlines = []
    for tags, pts in buildings:
        g = [game(q) for q in pts]
        xs, zs = [q[0] for q in g], [q[1] for q in g]
        if gx0 <= min(xs) and max(xs) <= gx1 and gz0 <= min(zs) and max(zs) <= gz1:
            inside += 1
            w, d = (max(xs) - min(xs)) // 3 * 3, (max(zs) - min(zs)) // 3 * 3
            kept += w >= 6 and d >= 6
            outlines.append({"id": tags["@id"], "rect": [min(xs), max(xs), min(zs), max(zs)], "levels": tags.get("building:levels")})
    # 同一個多邊形關聯可能有好幾個外環：id 相同時依位置排，輸出順序每次都一樣
    layout["buildings"] = sorted(outlines, key=lambda o: (o["id"][0], int(o["id"][1:]), o["rect"]))
    stats["anchor_outlines_in_bounds"] = inside
    stats["anchor_candidates"] = kept
    stats["street_measure"] = {n: {k: m[k] for k in ("samples", "p10", "p25", "p50")} for n, m in measured.items()}
    stats["hanzhong_red_house_x_scale"] = None
    rh = layout["landmarks"].get("西門紅樓")
    if rh:
        for t, p in ways:
            if t.get("name") == "西門紅樓" and "building" in t:
                xs = [q[0] for q in p]
                stats["hanzhong_red_house_x_scale"] = round((rh["rect"][1] - rh["rect"][0]) / (max(xs) - min(xs)), 2)
                break
    return layout, stats, game


def plaza_areas(ways, game, bounds):
    """OSM 的徒步區面（highway=pedestrian 加 area=yes）與廣場（place=square）：封閉的 way 取外接矩形、裁到邊界，
    裁完取到 0.1 m 後是空的就不要；依 way 編號排，輸出順序每次都一樣"""
    x0, x1, z0, z1 = bounds
    out = []
    for tags, pts in ways:
        is_area = (tags.get("highway") == "pedestrian" and tags.get("area") == "yes") or tags.get("place") == "square"
        if not is_area or len(pts) < 4 or pts[0] != pts[-1]:
            continue
        g = [game(q) for q in pts]
        xs, zs = [q[0] for q in g], [q[1] for q in g]
        rect = [max(min(xs), x0), min(max(xs), x1), max(min(zs), z0), min(max(zs), z1)]
        if float(ron_num(rect[0])) < float(ron_num(rect[1])) and float(ron_num(rect[2])) < float(ron_num(rect[3])):
            out.append({"id": tags["@id"], "name": tags.get("name"), "rects": [rect]})
    return sorted(out, key=lambda p: int(p["id"][1:]))


def diagonal_steps(ways, game, segments):
    """漢中街斜段：從峨嵋街南側立面線到成都路北側立面線每 6 m 切一列，每一列取路面落在這一列的外包矩形；
    路面＝OSM 折線兩側各半個漢中街路寬（折線往外半個路寬以內的點，沿折線每 1 cm 取樣）。最後一列不到 3 m 時併進前一列。
    立面線用資料檔裡的中線（取到 0.1 m）± 半個路寬，和路段接到路緣的算法一樣"""
    line = next(([game(q) for q in pts] for t, pts in ways if t["@id"] == DIAGONAL_WAY), None)
    if line is None:
        print(f"⚠️ 找不到漢中街斜段（{DIAGONAL_WAY}）")
        return None
    seg = {s["name"]: s for s in segments}
    top = round(seg["峨嵋街"]["z"], 1) + seg["峨嵋街"]["width"] / 2
    bottom = round(seg["成都路"]["z"], 1) - seg["成都路"]["width"] / 2
    half = seg["漢中街"]["width"] / 2
    samples = []
    for (ax, az), (bx, bz) in zip(line, line[1:]):
        n = max(1, math.ceil(math.dist((ax, az), (bx, bz)) / DIAGONAL_SAMPLE))
        samples += [(ax + (bx - ax) * k / n, az + (bz - az) * k / n) for k in range(n)]
    samples.append(line[-1])
    rows, z0 = [], top
    while z0 < bottom - 1e-6:
        z1 = min(z0 + DIAGONAL_STEP, bottom)
        if bottom - z1 < DIAGONAL_STEP / 2:
            z1 = bottom
        xs = []
        for x, z in samples:
            dz = 0.0 if z0 <= z <= z1 else min(abs(z - z0), abs(z - z1))
            if dz < half:
                w = math.sqrt(half * half - dz * dz)
                xs += [x - w, x + w]
        rows.append([min(xs), max(xs), z0, z1])
        z0 = z1
    return {"id": DIAGONAL_ID, "name": None, "rects": rows}


def crossing_lines(ways, game):
    """OSM 的穿越道（footway=crossing），換成遊戲座標的折線"""
    return [[game(p) for p in pts] for t, pts in ways if t.get("footway") == "crossing" and len(pts) > 1]


def crossing_on_centerline(lines, seg, along, search=15.0):
    """橫過 seg 中線的穿越道和中線的交點（沿路座標），離 along 不超過 search 的取最近的；沒有是 None"""
    ns = seg["axis"] == "z"
    center = seg["x"] if ns else seg["z"]
    best = None
    for line in lines:
        for (x0, z0), (x1, z1) in zip(line, line[1:]):
            # 橫向座標（南北向的路是 X、東西向是 Z）跨過中線的那一小段才算
            a0, a1 = (x0, x1) if ns else (z0, z1)
            if a0 == a1 or (a0 - center) * (a1 - center) > 0:
                continue
            t = (center - a0) / (a1 - a0)
            pos = z0 + t * (z1 - z0) if ns else x0 + t * (x1 - x0)
            if abs(pos - along) <= search and (best is None or abs(pos - along) < abs(best - along)):
                best = pos
    return best


def classify_signals(signals, segments, fx, fz, bounds, lines):
    """號誌點（每個路口各方向各一個）→ 合併到實際存在的交會處

    - 車道×車道＝路口號誌；車道×徒步街＝行人穿越號誌
    - 找不到交會處的（例如 6 號出口廣場穿越成都路）是路段中間的行人穿越號誌：沿路前後 15 m 內找橫過那條路中線的
      穿越道（lines），位置取穿越道和中線的交點；找不到的不收，記下原因（可能是沒進地圖的路口）
    """
    ns = [s for s in segments if s["axis"] == "z"]
    ew = [s for s in segments if s["axis"] == "x"]
    crossings = []
    for a in ns:
        for b in ew:
            # 路段停在交叉路的路緣，所以相交判斷要容許半個交叉路寬
            ta, tb = b["width"] / 2 + 1, a["width"] / 2 + 1
            if (min(b["from"], b["to"]) - tb <= a["x"] <= max(b["from"], b["to"]) + tb
                    and min(a["from"], a["to"]) - ta <= b["z"] <= max(a["from"], a["to"]) + ta):
                kind = "intersection" if a["kind"] == "road" and b["kind"] == "road" else "crossing"
                crossings.append((a, b, kind))
    # 同一處同時有車道交會與徒步交會（例如漢中街在漢口街由車道轉徒步）時，以車道路口為準
    crossings.sort(key=lambda c: c[2] != "intersection")
    hits, standalone = {}, []
    for p, tags in signals:
        x, z = fx(p[0]), fz(p[1])
        if not (bounds[0] <= x <= bounds[1] and bounds[2] <= z <= bounds[3]):
            continue
        # 停止線號誌（標了 traffic_signals:direction）通常在路口外 20–40 m；行人穿越號誌就在路口
        along = 40.0 if "traffic_signals:direction" in tags else 15.0
        best = None
        for a, b, kind in crossings:
            dx, dz = abs(x - a["x"]), abs(z - b["z"])
            # 號誌在南北路上：X 用南北路半寬＋15、Z 方向（沿本路往路口）用東西路半寬＋along；反之亦然
            ok_on_a = dx <= a["width"] / 2 + 15 and dz <= b["width"] / 2 + along
            ok_on_b = dz <= b["width"] / 2 + 15 and dx <= a["width"] / 2 + along
            if not (ok_on_a or ok_on_b):
                continue
            d = dx + dz
            if best is None or d < best[0] - 1e-6:
                best = (d, a["name"], b["name"], kind)
        if best:
            hits[(best[1], best[2])] = best[3]
            continue
        # 落在某路段上（沿路在範圍內、離中線不超過半寬＋15 m）才算路段中間的行人穿越
        cands = [sg for sg in segments
                 if min(sg["from"], sg["to"]) - 5 <= (z if sg["axis"] == "z" else x) <= max(sg["from"], sg["to"]) + 5
                 and abs((x - sg["x"]) if sg["axis"] == "z" else (z - sg["z"])) <= sg["width"] / 2 + 15]
        if cands:
            near = min(cands, key=lambda sg: abs((x - sg["x"]) if sg["axis"] == "z" else (z - sg["z"])))
            standalone.append({"on": near["name"], "at": [round(x), round(z)]})
    dedup = []
    for s in standalone:
        if all(abs(s["at"][0] - d["at"][0]) + abs(s["at"][1] - d["at"][1]) > 20 for d in dedup):
            dedup.append(s)
    midblocks, skipped = [], []
    for s in dedup:
        seg = next(sg for sg in segments if sg["name"] == s["on"])
        x, z = s["at"]
        at = crossing_on_centerline(lines, seg, z if seg["axis"] == "z" else x)
        if at is None:
            skipped.append(f"{s['on']} ({x}, {z})：附近沒有橫過這條路的穿越道，可能是沒進地圖的路口，略過")
        elif not any(m["street"] == s["on"] and abs(m["at"] - at) < 0.05 for m in midblocks):
            midblocks.append({"street": s["on"], "at": round(at, 1), "signal": [x, z]})
    return {"intersections": sorted([list(k) for k, v in hits.items() if v == "intersection"]),
            "crossings": sorted([list(k) for k, v in hits.items() if v == "crossing"]),
            "midblocks": sorted(midblocks, key=lambda m: (m["street"], m["at"])),
            "skipped": skipped}


def compute_stats(buildings, ns3, ew3, segments):
    kx0, kx1 = ns3[0][1] - ns3[0][2] / 2, ns3[-1][1] + ns3[-1][2] / 2
    kz0, kz1 = ew3[0][1] - ew3[0][2] / 2, ew3[-1][1] + ew3[-1][2] / 2
    core = [(t, p) for t, p in buildings if all(kx0 <= q[0] <= kx1 and kz0 <= q[1] <= kz1 for q in p)]
    levels = []
    for t, _ in core:
        try:
            levels.append(int(float(t.get("building:levels"))))
        except (TypeError, ValueError):
            pass
    # 道路面積（真實，核心範圍內）：只算路段實際存在的部分
    ns_len = {n: 0.0 for n, _, _ in ns3}
    ew_len = {n: 0.0 for n, _, _ in ew3}
    road_area = 0.0
    # 核心範圍的道路面積用真實座標；主格子的南北路長度取核心南北距離（漢中街只算漢口街到峨嵋街）
    for n, c, w in ns3:
        span = (kz1 - kz0) if n != "漢中街" else abs(dict((m, cc) for m, cc, _ in ew3)["峨嵋街"] - dict((m, cc) for m, cc, _ in ew3)["漢口街"])
        road_area += w * span
    for n, c, w in ew3:
        road_area += w * (kx1 - kx0)
    road_area -= sum(a * b for _, _, a in ns3 for _, _, b in ew3)
    block_area = (kx1 - kx0) * (kz1 - kz0) - road_area
    # 臨街面（遊戲座標）：每個路段兩側；交叉路段碰到本路哪一側的路緣，就從那一側扣掉它的寬度
    frontage = 0.0
    for sg in segments:
        lo, hi = sorted((sg["from"], sg["to"]))
        mine = sg["z"] if sg["axis"] == "x" else sg["x"]
        near_edge, far_edge = mine - sg["width"] / 2, mine + sg["width"] / 2
        side_len = {"near": hi - lo, "far": hi - lo}
        for o in segments:
            if o["axis"] == sg["axis"]:
                continue
            pos = o["x"] if o["axis"] == "z" else o["z"]
            if not lo < pos < hi:
                continue
            o_lo, o_hi = sorted((o["from"], o["to"]))
            # 交叉路段要真的碰到這一側的路緣（範圍涵蓋路緣，容許 1 m）
            if o_lo <= near_edge + 1 and o_hi >= near_edge - 1:
                side_len["near"] -= o["width"]
            if o_lo <= far_edge + 1 and o_hi >= far_edge - 1:
                side_len["far"] -= o["width"]
        frontage += max(0.0, side_len["near"]) + max(0.0, side_len["far"])
    return {
        "frontage_note": "只算路段實際存在的部分",
        "core_buildings": len(core),
        "core_block_coverage": sum(polygon_area(p) for _, p in core) / block_area,
        "levels_tagged_ratio": len(levels) / len(core) if core else 0,
        "levels_median": statistics.median(levels) if levels else None,
        "frontage_m": frontage,
    }


def svg_header(width, height):
    font = f"@font-face{{font-family:'NotoTC';src:url('file://{FONT}');}}" if os.path.exists(FONT) else ""
    return [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0f}" height="{height:.0f}" font-family="NotoTC, sans-serif">',
            f"<style>{font}</style>", '<rect width="100%" height="100%" fill="#f4f1ea"/>']


def svg_title(lines, width):
    """標題最後畫、底下墊一塊底色，不會被地圖蓋住"""
    h = 30 + 24 * (len(lines) - 1) + 12
    out = [f'<rect x="0" y="0" width="{width:.0f}" height="{h}" fill="#f4f1ea" opacity="0.93"/>']
    for i, (size, color, text) in enumerate(lines):
        out.append(f'<text x="12" y="{26 + 24 * i}" font-size="{size}" fill="{color}">{text}</text>')
    return out


def svg_compare(ways, buildings, layout):
    X0, X1, Z0, Z1, S = -430, 440, -420, 330, 1.6
    P = lambda p: f"{(p[0] - X0) * S:.1f},{(p[1] - Z0) * S + 60:.1f}"
    size = ((X1 - X0) * S, (Z1 - Z0) * S + 60)
    out = svg_header(*size)
    for _, pts in buildings:
        out.append(f'<polygon points="{" ".join(P(p) for p in pts)}" fill="#cfc8bb" stroke="#b5ad9f" stroke-width="0.6"/>')
    for t, pts in ways:
        hw = t.get("highway")
        if not hw or len(pts) < 2:
            continue
        if hw in ("footway", "steps", "path", "corridor", "cycleway", "service"):
            wdt, col = 1.2, "#9a9a9a"
        elif hw in ("primary", "secondary", "tertiary", "trunk", "primary_link", "secondary_link"):
            wdt, col = 7, "#4a4a4a"
        elif hw in ("pedestrian", "living_street"):
            wdt, col = 5, "#c98b3a"
        else:
            wdt, col = 3.5, "#666"
        out.append(f'<polyline points="{" ".join(P(p) for p in pts)}" fill="none" stroke="{col}" stroke-width="{wdt}" stroke-linecap="round" opacity="0.85"/>')
    out.append(f'<rect x="{(-147 - X0) * S:.1f}" y="{(-164 - Z0) * S + 60:.1f}" width="{228 * S:.1f}" height="{158 * S:.1f}" fill="#e0303020" stroke="#d62828" stroke-width="3"/>')
    for i, (n, (orient, c, _)) in enumerate(STREETS.items()):
        if orient == "ns":
            out.append(f'<text x="{(c - X0) * S + 4:.1f}" y="{(-300 - Z0) * S + 56 + 18 * (i % 2):.1f}" font-size="14" fill="#1d3557" font-weight="bold">{n}</text>')
        else:
            out.append(f'<text x="8" y="{(c - Z0) * S + 56:.1f}" font-size="14" fill="#1d3557" font-weight="bold">{n}</text>')
    out.append(f'<line x1="20" y1="{size[1] - 20:.0f}" x2="{20 + 100 * S:.0f}" y2="{size[1] - 20:.0f}" stroke="#222" stroke-width="3"/><text x="20" y="{size[1] - 28:.0f}" font-size="13">100 m</text>')
    out += svg_title([(20, "#222", f"真實西門町（轉正 {abs(GRID_ROTATION_DEG):.0f}°）與現在地圖的面積比較"),
                      (13, "#555", f"{ATTRIBUTION}｜灰＝建築、深灰＝道路、橘＝徒步區｜紅框＝現在地圖的面積 228×158 m（同比例）——現在的地圖其實涵蓋同一片街道，只是東西壓到 0.30、南北 0.39")], size[0])
    out.append("</svg>")
    return "\n".join(out), size


def svg_plan(ways, buildings, layout, game):
    b = layout["bounds"]
    W0, W1, Z0, Z1 = b["min_x"], b["max_x"], b["min_z"], b["max_z"]
    M, S = 40, 2.6
    X0, ZA = W0 - M, Z0 - M
    P = lambda x, z: f"{(x - X0) * S:.1f},{(z - ZA) * S + 70:.1f}"
    size = ((W1 - W0 + 2 * M) * S, (Z1 - Z0 + 2 * M) * S + 90)
    inside = lambda x, z: W0 - 5 <= x <= W1 + 5 and Z0 - 5 <= z <= Z1 + 5
    o = svg_header(*size)
    for _, pts in buildings:
        g = [game(p) for p in pts]
        if all(inside(*p) for p in g):
            o.append(f'<polygon points="{" ".join(P(*p) for p in g)}" fill="#cfc8bb" stroke="#a89f90" stroke-width="0.8"/>')
    for s in sorted(layout["segments"], key=lambda sg: sg["kind"] == "road"):  # 車道後畫：路口路面歸車道
        col = "#e09a3e" if s["kind"] == "pedestrian" else "#5b5b5b"
        a, c = sorted((s["from"], s["to"]))
        if s["axis"] == "z":
            o.append(f'<rect x="{(s["x"] - s["width"] / 2 - X0) * S:.1f}" y="{(a - ZA) * S + 70:.1f}" width="{s["width"] * S:.1f}" height="{(c - a) * S:.1f}" fill="{col}" opacity="0.65"/>')
        else:
            o.append(f'<rect x="{(a - X0) * S:.1f}" y="{(s["z"] - s["width"] / 2 - ZA) * S + 70:.1f}" width="{(c - a) * S:.1f}" height="{s["width"] * S:.1f}" fill="{col}" opacity="0.65"/>')
    for t, pts in ways:
        if t.get("highway") in ("pedestrian", "living_street") and len(pts) > 1:
            g = [game(p) for p in pts]
            if any(inside(*p) for p in g):
                o.append(f'<polyline points="{" ".join(P(*p) for p in g)}" fill="none" stroke="#c97a1e" stroke-width="3" stroke-dasharray="6 4" opacity="0.9"/>')
    seg_x = {sg["name"]: sg["x"] for sg in layout["segments"] if sg["axis"] == "z"}
    seg_z = {sg["name"]: sg["z"] for sg in layout["segments"] if sg["axis"] == "x"}
    for nx, nz in layout["signals"]["intersections"]:
        o.append(f'<circle cx="{(seg_x[nx] - X0) * S:.1f}" cy="{(seg_z[nz] - ZA) * S + 70:.1f}" r="9" fill="#2a9d8f" stroke="#fff" stroke-width="2"/>')
    for nx, nz in layout["signals"]["crossings"]:
        o.append(f'<rect x="{(seg_x[nx] - X0) * S - 7:.1f}" y="{(seg_z[nz] - ZA) * S + 63:.1f}" width="14" height="14" fill="#8ecae6" stroke="#fff" stroke-width="2"/>')
    for mb in layout["signals"]["midblocks"]:
        mx, mz = (seg_x[mb["street"]], mb["at"]) if mb["street"] in seg_x else (mb["at"], seg_z[mb["street"]])
        o.append(f'<rect x="{(mx - X0) * S - 7:.1f}" y="{(mz - ZA) * S + 63:.1f}" width="14" height="14" fill="#8ecae6" stroke="#1d3557" stroke-width="2"/>')
    o.append(f'<rect x="{(W0 - X0) * S:.1f}" y="{(Z0 - ZA) * S + 70:.1f}" width="{(W1 - W0) * S:.1f}" height="{(Z1 - Z0) * S:.1f}" fill="none" stroke="#d62828" stroke-width="4"/>')
    for name, v in layout["landmarks"].items():
        if "rect" in v:
            x0, x1, z0, z1 = v["rect"]
            o.append(f'<rect x="{(x0 - X0) * S:.1f}" y="{(z0 - ZA) * S + 70:.1f}" width="{(x1 - x0) * S:.1f}" height="{(z1 - z0) * S:.1f}" fill="#e76f5155" stroke="#c0392b" stroke-width="2"/>')
            o.append(f'<text x="{(x0 - X0) * S + 4:.1f}" y="{(z0 - ZA) * S + 88:.1f}" font-size="16" fill="#7a2e1b" font-weight="bold">{name}</text>')
        else:
            cx, cy = (v["point"][0] - X0) * S, (v["point"][1] - ZA) * S + 70
            o.append(f'<circle cx="{cx:.1f}" cy="{cy:.1f}" r="7" fill="#e76f51" stroke="#fff" stroke-width="2"/><text x="{cx + 9:.1f}" y="{cy + 6:.1f}" font-size="15" fill="#7a2e1b" font-weight="bold">{name}</text>')
    labeled = []
    for s in layout["segments"]:
        if s["name"] in labeled:
            continue
        labeled.append(s["name"])
        if s["axis"] == "z":
            stagger = 20 * (sum(1 for n in labeled if n in seg_x) % 2)
            o.append(f'<text x="{(s["x"] - X0) * S + 6:.1f}" y="{(Z0 - ZA) * S + 44 + stagger:.1f}" font-size="17" fill="#1d3557" font-weight="bold">{s["name"]} X{s["x"]:.0f}（{s["width"]:g} m）</text>')
        else:
            o.append(f'<text x="{(W0 - X0) * S + 4:.1f}" y="{(s["z"] - s["width"] / 2 - ZA) * S + 64:.1f}" font-size="17" fill="#1d3557" font-weight="bold">{s["name"]} Z{s["z"]:.0f}（{s["width"]:g} m）</text>')
    o.append(f'<line x1="20" y1="{size[1] - 18:.0f}" x2="{20 + 50 * S:.0f}" y2="{size[1] - 18:.0f}" stroke="#222" stroke-width="4"/><text x="20" y="{size[1] - 26:.0f}" font-size="15">50 m</text>')
    o += svg_title([(24, "#222", f"新西門町規劃預覽（街廓壓 {BLOCK_SCALE:.0%}、路寬照真實、轉正）— {W1 - W0:.0f}×{Z1 - Z0:.0f} m"),
                    (15, "#555", f"建築輪廓與地標換算自 {ATTRIBUTION}｜紅框＝可活動範圍｜深灰＝車道、橘＝徒步街｜綠圓＝路口號誌、藍方塊＝行人穿越號誌｜原點＝漢中街×峨嵋街")], size[0])
    o.append("</svg>")
    return "\n".join(o), size


def ron_num(v):
    """遊戲座標取到 0.1 m：資料檔好讀，OSM 節點大多數的微小編輯也不會改到它"""
    r = round(v, 1)
    return f"{0.0 if r == 0 else r:.1f}"


def ron_curb(v):
    """路緣的座標（取到 0.1 m 的中線 ± 半個路寬）最多兩位小數，照實寫"""
    r = round(v, 2)
    text = f"{0.0 if r == 0 else r:.2f}"
    return text[:-1] if text.endswith("0") else text


def ron_segment_ends(seg, segments):
    """路段兩端寫進資料檔的座標：接到交叉路的那一端，用「資料檔裡那條路的中線（已取到 0.1 m）± 半個路寬」算，
    路段才會剛好接在路緣上。各自四捨五入的話，端點和路緣會差到 0.05 m，遊戲會判成沒接上"""
    centers = {s["name"]: round(s["x"] if s["axis"] == "z" else s["z"], 1) for s in segments}
    widths = {s["name"]: s["width"] for s in segments}
    out = []
    for value, cross, sign in ((seg["from"], seg["ends"][0], 1), (seg["to"], seg["ends"][1], -1)):
        if cross in centers:
            # 起點接在交叉路的遠側路緣（中線 + 半寬），終點接在近側路緣（中線 − 半寬）
            curb = centers[cross] + sign * widths[cross] / 2
            # 和換算出來的端點只該差在取整（各 0.05 m）；差更多就是指錯交叉路了
            assert abs(curb - value) < 0.11, f"{seg['name']} 的端點 {value} 離 {cross} 的路緣 {curb} 太遠"
            out.append(ron_curb(curb))
        else:
            out.append(ron_num(value))
    return out


def ron_oneway(value):
    """單行的路段才寫 oneway（遊戲那邊不寫是雙向）：往沿路座標變大是 Increasing、變小是 Decreasing"""
    return {None: "", "+": ", oneway: Some(Increasing)", "-": ", oneway: Some(Decreasing)"}[value]


def ron_rect(x0, x1, z0, z1):
    return f"(min_x: {ron_num(x0)}, max_x: {ron_num(x1)}, min_z: {ron_num(z0)}, max_z: {ron_num(z1)})"


def ron_levels(value):
    """OSM 的 building:levels：是正整數才輸出，其他（沒標、小數、"4;5" 這類）當成沒標"""
    try:
        levels = float(value)
    except (TypeError, ValueError):
        return "None"
    return f"Some({int(levels)})" if levels >= 1 and levels == int(levels) else "None"


def ron_text(layout):
    """遊戲讀的 OSM 衍生資料檔：只做座標換算，不做篩選、裁切（那些規則在遊戲程式裡，有測試）"""
    src = layout["source"]
    edits = src["latest_edit"]
    b = layout["bounds"]
    out = [
        "// 西門町地圖：OpenStreetMap 衍生的幾何資料。由 tools/map/ximending_osm.py 產生，不要手改",
        f"// {ATTRIBUTION}，https://www.openstreetmap.org/copyright",
        f"// 來源快照：{src['file']}（最新編輯 node {edits['node']}、way {edits['way']}、relation {edits['relation']}）",
        f"// 換算：整張圖轉正 {abs(GRID_ROTATION_DEG)}°、街廓長度壓到 {BLOCK_SCALE} 倍、路寬不壓；原點＝漢中街中心 × 峨嵋街中心",
        "// 座標：+X 東、+Z 南，單位公尺",
        "(",
        "    // 可活動範圍",
        f"    bounds: {ron_rect(b['min_x'], b['max_x'], b['min_z'], b['max_z'])},",
        "    // 路網：at 是中線位置（南北向是 X、東西向是 Z），from／to 是沿路方向的起訖；路寬是兩側建築立面之間的距離。",
        "    // 接到交叉路的那一端剛好在那條路的路緣（中線 ± 半個路寬）；oneway 是單行的方向（依 OSM 標註的長度加權），",
        "    // Increasing 往沿路座標變大（南北向往南、東西向往東）、Decreasing 往變小，沒寫是雙向",
        "    roads: [",
    ]
    for s in layout["segments"]:
        ns = s["axis"] == "z"
        start, end = ron_segment_ends(s, layout["segments"])
        out.append(
            f'        (street: "{s["name"]}", axis: {"NorthSouth" if ns else "EastWest"}, at: {ron_num(s["x"] if ns else s["z"])}, '
            f'width: {ron_num(s["width"])}, from: {start}, to: {end}, '
            f'kind: {"Asphalt" if s["kind"] == "road" else "Pedestrian"}{ron_oneway(s["oneway"])}),'
        )
    out += ["    ],", "    // 有號誌的路口：兩條路名（南北向, 東西向）", "    signal_junctions: ["]
    ns_names = {s["name"] for s in layout["segments"] if s["axis"] == "z"}
    for a, c in layout["signals"]["intersections"]:
        ns, ew = (a, c) if a in ns_names else (c, a)
        out.append(f'        ("{ns}", "{ew}"),')
    out += ["    ],", "    // 行人穿越號誌（車行道×徒步街）：兩條路名（南北向, 東西向）", "    crossing_signals: ["]
    for a, c in layout["signals"]["crossings"]:
        ns, ew = (a, c) if a in ns_names else (c, a)
        out.append(f'        ("{ns}", "{ew}"),')
    out += ["    ],", "    // 路段中間的行人穿越號誌：路名與沿路座標（OSM 穿越道和路中線的交點）", "    midblock_signals: ["]
    for mb in layout["signals"]["midblocks"]:
        out.append(f'        (street: "{mb["street"]}", at: {ron_num(mb["at"])}),')
    out += ["    ],", "    // 地標的輪廓：外接矩形與 OSM 標的樓層數（沒標是 None）", "    landmarks: ["]
    for name, lm in layout["landmarks"].items():
        if "rect" not in lm:
            continue
        levels = f"Some({int(float(lm['levels']))})" if lm["levels"] else "None"
        out.append(f'        (name: "{name}", rect: {ron_rect(*lm["rect"])}, levels: {levels}),')
    out += [
        "    ],",
        "    // 邊界內每一個 OSM 建築輪廓：id 是 OSM 的 way（w）或 relation（r）編號，rect 是外接矩形，",
        "    // levels 是標的樓層數（沒標或不是整數是 None）。地標的輪廓也在裡面",
        "    buildings: [",
    ]
    for b in layout["buildings"]:
        out.append(f'        (id: "{b["id"]}", rect: {ron_rect(*b["rect"])}, levels: {ron_levels(b["levels"])}),')
    out += [
        "    ],",
        "    // 徒步廣場：id 是 OSM 的 way 編號（漢中街斜段除外），name 是 OSM 標的名稱（沒標是 None）。",
        "    // OSM 的徒步區面與廣場取外接矩形；漢中街斜段是 OSM 折線兩側各半個路寬的路面，從峨嵋街南側立面線到",
        "    // 成都路北側立面線每 6 m 一列（列的上下緣和路緣一樣照實寫到 0.05 m）",
        "    plazas: [",
    ]
    for p in layout["plazas"]:
        name = f'Some("{p["name"]}")' if p["name"] else "None"
        if p["id"] == DIAGONAL_ID:
            out.append(f'        (id: "{p["id"]}", name: {name}, rects: [')
            for x0, x1, z0, z1 in p["rects"]:
                out.append(f"            (min_x: {ron_num(x0)}, max_x: {ron_num(x1)}, min_z: {ron_curb(z0)}, max_z: {ron_curb(z1)}),")
            out.append("        ]),")
        else:
            rects = ", ".join(ron_rect(*r) for r in p["rects"])
            out.append(f'        (id: "{p["id"]}", name: {name}, rects: [{rects}]),')
    out += ["    ],", ")", ""]
    return "\n".join(out)


def find_chrome():
    mac = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    if os.path.exists(mac):
        return mac
    for name in ("google-chrome", "google-chrome-stable", "chromium", "chromium-browser"):
        if shutil.which(name):
            return shutil.which(name)
    return None


def to_png(svg_path, size):
    chrome = find_chrome()
    if not chrome:
        print("找不到 Chrome，略過 PNG")
        return
    png = svg_path[:-4] + ".png"
    if os.path.exists(png):
        os.remove(png)  # 先刪掉舊檔，轉檔失敗才不會被誤當成功
    subprocess.run([chrome, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--allow-file-access-from-files",
                    f"--window-size={size[0]:.0f},{size[1]:.0f}", f"--screenshot={png}", "file://" + os.path.abspath(svg_path)],
                   check=False, capture_output=True)
    print("PNG:", png if os.path.exists(png) else "（轉檔失敗）")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True, help="輸出資料夾")
    ap.add_argument("--osm", help="已下載的 .osm 或 .osm.xz；省略則從 OSM 官方 API 下載一次")
    ap.add_argument("--snapshot", help="把這次用的 .osm 去掉貢獻者帳號資訊後壓成 xz 另存（.osm.xz）")
    ap.add_argument("--png", action="store_true", help="用 Chrome 無頭模式另存 PNG")
    ap.add_argument("--ron", help="另外輸出遊戲讀的 OSM 衍生資料檔（.ron）")
    args = ap.parse_args()
    if args.snapshot and not args.snapshot.endswith(".xz"):
        ap.error("--snapshot 寫出的是 xz 壓縮檔，檔名要以 .xz 結尾")
    os.makedirs(args.out, exist_ok=True)
    osm = args.osm
    if not osm:
        osm = os.path.join(args.out, "ximending.osm")
        req = urllib.request.Request(OSM_URL.format(*OSM_BBOX), headers={"User-Agent": "map-research-script/1.0"})
        with urllib.request.urlopen(req, timeout=120) as r, open(osm, "wb") as f:
            f.write(r.read())
    if args.snapshot:
        write_snapshot(osm, args.snapshot)
        # 之後都從存下來的快照算：資料檔記的來源、算出來的結果，和快照是同一份
        osm = args.snapshot
    meta, pois, ways, buildings, signals = load_osm(osm)
    layout, stats, game = build_layout(meta, pois, ways, buildings, signals)
    with open(os.path.join(args.out, "ximending_layout.json"), "w", encoding="utf-8") as f:
        json.dump({**layout, "stats": stats}, f, ensure_ascii=False, indent=2)
    for name, (svg, size) in {"ximending_compare.svg": svg_compare(ways, buildings, layout),
                              "ximending_plan.svg": svg_plan(ways, buildings, layout, game)}.items():
        path = os.path.join(args.out, name)
        with open(path, "w", encoding="utf-8") as f:
            f.write(svg)
        if args.png:
            to_png(path, size)
    if args.ron:
        with open(args.ron, "w", encoding="utf-8") as f:
            f.write(ron_text(layout))
    b = layout["bounds"]
    print(f"資料：{meta['file']}（{meta['generator']}），最新編輯 {meta['latest_edit']}")
    print(f"範圍 X {b['min_x']:.1f}〜{b['max_x']:.1f}、Z {b['min_z']:.1f}〜{b['max_z']:.1f}（{b['max_x'] - b['min_x']:.0f}×{b['max_z'] - b['min_z']:.0f} m）")
    for s in layout["segments"]:
        pos = f"X {s['x']:.1f}" if s["axis"] == "z" else f"Z {s['z']:.1f}"
        print(f"  {s['name']} {pos}：{s['from']:.1f}〜{s['to']:.1f}，寬 {s['width']:g} m，{s['kind']}，單行 {s['oneway']}")
    sg = layout["signals"]
    print(f"路口號誌 {len(sg['intersections'])}：{sg['intersections']}")
    print(f"行人穿越號誌 {len(sg['crossings'])}：{sg['crossings']}")
    print(f"路段中間的行人穿越號誌 {len(sg['midblocks'])}：{sg['midblocks']}")
    for note in sg["skipped"]:
        print(f"  {note}")
    print(f"徒步廣場 {len(layout['plazas'])} 塊：{[(p['id'], p['name'], len(p['rects'])) for p in layout['plazas']]}")
    print(f"統計：核心 OSM 建築 {stats['core_buildings']} 棟、覆蓋街廓 {stats['core_block_coverage']:.1%}、"
          f"有樓層 {stats['levels_tagged_ratio']:.0%}、樓層中位數 {stats['levels_median']}、臨街面 {stats['frontage_m']:.0f} m、紅樓東西比例 {stats['hanzhong_red_house_x_scale']}")
    print(f"錨點：邊界內輪廓 {stats['anchor_outlines_in_bounds']} 個，取 3 m 倍數後兩邊都 ≥ 6 m 的 {stats['anchor_candidates']} 個")
    print(f"路寬取樣：{stats['street_measure']}")


if __name__ == "__main__":
    main()
