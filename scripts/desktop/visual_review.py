import itertools
import json
import subprocess
import tempfile
from pathlib import Path

ENGINE = Path(__file__).with_name("macos") / "visual.swift"
SCHEMA = 3
FIELDS = {
    "width": "宽度",
    "height": "高度",
    "x": "横坐标",
    "y": "纵坐标",
    "radius": "圆角",
    "border": "边框",
    "stroke": "边框色",
    "fill": "填充色",
    "color": "底色",
    "ink": "对比色",
    "gap": "间距",
}
COLORS = {"color", "ink", "stroke", "fill"}
RULES = {
    "actions": ("height", "radius", "border", "fill", "stroke", "color"),
    "reply-tools": ("width", "height", "radius", "gap", "ink"),
    "badge": ("height", "radius", "gap"),
    "reactions": ("height", "radius", "gap", "ink"),
    "reaction-groups": ("width", "height"),
    "primary": ("height", "radius"),
    "switches": ("width", "height", "radius"),
    "chips": ("height", "radius", "gap", "fill", "color"),
    "menus": ("height", "radius", "border", "fill", "stroke"),
    "segments": ("height", "radius"),
    "tabs": ("height",),
    "inputs": ("height",),
    "cards": ("width", "height", "radius"),
    "controls": ("height", "width"),
    "sidebar": ("height", "width", "radius", "gap"),
    "retry": ("height", "radius"),
    "sharing": ("width", "height"),
    "composer-tools": ("width", "height", "radius"),
    "send": ("height", "radius"),
    "account-selectors": ("height", "width", "gap", "radius"),
}
SUBSETS = {
    "cards": {"anime/base", "film/base"},
    "reply-tools": {"reply-tools/image", "reply-tools/emoji", "reply-tools/mention", "reply-tools/math"},
    "controls": {"controls/0", "controls/2", "controls/4", "controls/5", "controls/6"},
}


def environment(m):
    return m["theme"], m["viewport"], m["scale"], m.get("signed_in", False), m.get("fixture", False)


def stable(m, page):
    if m.get("fixture"):
        return page not in {
            "播放/实际播放帧",
            "播放/系统全屏",
            "播放/画中画",
            "播放/画中画/悬停",
            "直播/直播间",
        }
    area = page.split("/")[0]
    return area in ("设置", "设置详情", "设置展开", "设置搜索", "异常状态") and not (
        m.get("signed_in") and page == "设置/账号"
    )


def region(p):
    x, y, w, h = p["rect"]
    l, t, _, _ = p["crop"]
    return [x - l, y - t, w, h]


def paint_metrics(p, frame):
    result = {}
    for quad in frame.get("paint", []):
        if any(abs(x - y) > 1 for x, y in zip(quad["rect"], p["rect"], strict=True)):
            continue
        if quad["fill"] and not quad["fill"].endswith("00"):
            result["fill"] = quad["fill"]
        if quad["border"] and not quad["stroke"].endswith("00"):
            result.update(stroke=quad["stroke"], border=quad["border"])
        if len(set(quad["radius"])) == 1:
            result["radius"] = round(quad["radius"][0], 2)
    if result:
        result.setdefault("border", 0)
    return result


def difference(k, a, b):
    if k in COLORS:
        left, right = bytes.fromhex(a[1:]), bytes.fromhex(b[1:])
        return max(abs(x - y) for x, y in zip(left, right, strict=True)) >= 8
    return abs(a - b) >= 1 if k not in ("radius", "border") else abs(a - b) >= 0.5


def consistency(m, metrics):
    parts = {p["id"]: p for p in m["components"]}
    findings = []
    for sheet in m["sheets"]:
        key = sheet["id"]
        if key not in RULES:
            continue
        members = [parts[k] for k in sheet["parts"] if key not in SUBSETS or k in SUBSETS[key]]
        issues = []
        for field in RULES[key]:
            if field == "gap":
                values = {}
                for a, b in itertools.pairwise(members):
                    if a["page"] != b["page"]:
                        continue
                    x, y, w, h = a["rect"]
                    u, v, bw, bh = b["rect"]
                    if abs(y + h / 2 - v - bh / 2) <= 1:
                        gap = u - x - w
                    elif abs(x + w / 2 - u - bw / 2) <= 1:
                        gap = v - y - h
                    else:
                        continue
                    if 0 <= gap <= 40 * m["scale"]:
                        values[a["code"] + "–" + b["code"]] = gap / m["scale"]
            else:
                values = {
                    p["code"]: metrics[p["code"]][field]
                    for p in members
                    if field in metrics[p["code"]] and not (field in COLORS and p["id"] == "actions/clear")
                }
            vals = list(values.values())
            if any(difference(field, v, w) for i, v in enumerate(vals) for w in vals[:i]):
                issues.append({"field": field, "values": values})
        if issues:
            findings.append({"code": sheet["code"], "issues": issues})
    return findings


def analyze(root, m, old, prior, exe):
    run = root / m["id"]
    pages = {p["code"]: p for p in m["pages"] if p["status"] == "captured"}
    parts = {p["code"]: p for p in m["components"]}
    former = {p["code"]: p for p in old["components"]} if old else {}
    earlier = {p["code"]: p for p in old["pages"] if p["status"] == "captured"} if old else {}
    jobs = []
    metrics = {}
    changes = []
    updated = set(m.get("updated", []))
    incremental = bool(old and old["id"] == m.get("base"))
    needed = {
        p["page"] for p in parts.values() if not incremental or p["page"] in updated or p["code"] not in prior
    }
    frames = {}
    with (run / "pages/frames.jsonl").open() as f:
        for line in f:
            frame = json.loads(line)
            if frame["path"] in needed:
                frames[frame["path"]] = frame

    def job(code, p, prev, component):
        item = {
            "code": code,
            "file": str(run / p["file"]),
            "cursor": p.get("role") in ("TextField", "TextArea")
            or p["state"] in ("输入焦点", "长文本", "匹配结果", "空数据"),
        }
        if component:
            item["region"] = region(p)
        if prev:
            item["previous"] = str(root / old["id"] / prev["file"])
            if component:
                item["before"] = region(prev)
        jobs.append(item)

    for code, p in parts.items():
        if p["page"] not in needed:
            metrics[code] = prior[code]
            continue
        x, y, w, h = p["rect"]
        metrics[code] = dict(
            zip(("x", "y", "width", "height"), [v / m["scale"] for v in (x, y, w, h)], strict=True)
        )
        metrics[code].update(paint_metrics(p, frames[p["page"]]))
        if p["role"] != "Group" and (
            stable(m, p["page"])
            or not p["id"].startswith(("home/", "live/", "anime/", "film/", "reactions/", "controls/"))
        ):
            job(code, p, former.get(code), True)
    for code, p in pages.items():
        if code in earlier and stable(m, p["id"]) and (not incremental or p["id"] in updated):
            job(code, p, earlier[code], False)
    raw = json.loads(subprocess.check_output([exe], input=json.dumps(jobs).encode()))
    for code, values in metrics.items():
        values.update({k: v for k, v in raw.get(code, {}).items() if k in ("color", "ink")})
    if old:
        for code in sorted(parts.keys() | former.keys()):
            p = parts.get(code) or former[code]
            if incremental and p["page"] not in updated:
                continue
            if code not in parts or code not in former:
                changes.append(
                    {"code": code, "page": p["page_code"], "status": "新增" if code in parts else "缺失"}
                )
                continue
            now = metrics[code]
            before = prior[code]
            delta = raw.get(code, {}).get("delta")
            diffs = {
                k: [before[k], now[k]]
                for k in FIELDS
                if k in now and k in before and difference(k, before[k], now[k])
            }
            if "fill" in diffs:
                diffs.pop("color", None)
            if diffs or delta:
                changes.append({"code": code, "page": p["page_code"], "fields": diffs, "delta": delta})
        failed = {p["code"] for p in m["pages"] if p["status"] == "failed"}
        was_failed = {p["code"] for p in old["pages"] if p["status"] == "failed"}
        for code in sorted(pages.keys() | earlier.keys()):
            p = pages.get(code) or earlier[code]
            if incremental and p["id"] not in updated:
                continue
            delta = raw.get(code, {}).get("delta")
            if code not in earlier or code not in pages:
                status = "新增" if code in pages else "缺失"
                if code in failed or code in was_failed:
                    status = "采集失败" if code in failed else "恢复采集"
                changes.append({"code": code, "page": code, "status": status})
            elif delta:
                changes.append({"code": code, "page": code, "delta": delta})
    return {
        "schema": SCHEMA,
        "baseline": old["id"] if old else None,
        "metrics": metrics,
        "changes": changes,
        "checks": consistency(m, metrics),
        "compared": sum("previous" in job for job in jobs),
    }


def reports(root, batches):
    results = {}
    previous = {}
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "visual"
        for m in reversed(batches):
            directory = root / m["id"]
            path = directory / "review.json"
            old = previous.get(environment(m))
            previous[environment(m)] = m
            baseline = old["id"] if old else None
            report = json.loads(path.read_text()) if path.exists() else {}
            refresh = (
                report.get("schema") != SCHEMA
                or report.get("baseline") != baseline
                or path.stat().st_mtime_ns < (directory / "manifest.json").stat().st_mtime_ns
                or (old and path.stat().st_mtime_ns < (root / baseline / "manifest.json").stat().st_mtime_ns)
            )
            if refresh:
                if not exe.exists():
                    subprocess.run(["swiftc", "-O", ENGINE, "-o", exe], check=True)
                prior = results[baseline]["metrics"] if old else {}
                report = analyze(root, m, old, prior, exe)
            elif report["checks"] != (checks := consistency(m, report["metrics"])):
                report["checks"] = checks
                refresh = True
            if refresh:
                with tempfile.NamedTemporaryFile(mode="w", dir=directory, delete=False) as f:
                    json.dump(report, f, ensure_ascii=False, indent=2)
                Path(f.name).replace(path)
            results[m["id"]] = report
    return {key: {k: v for k, v in r.items() if k != "metrics"} for key, r in results.items()}
