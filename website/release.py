import json
import re
import sys
from datetime import datetime
from pathlib import Path
from urllib.request import Request, urlopen
from zoneinfo import ZoneInfo


def write_changed(path, content):
    if path.exists() and path.read_text() == content:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    staged = path.with_name("." + path.name + ".next")
    staged.write_text(content)
    staged.replace(path)


def desktop_release(required):
    api = "https://api.github.com/repos/mengdehong/GiliGili/releases"
    with urlopen(f"{api}/latest", timeout=20) as response:
        latest = json.load(response)
    if required.issubset(asset["name"] for asset in latest["assets"]):
        return latest

    with urlopen(f"{api}?per_page=100", timeout=20) as response:
        releases = json.load(response)
    for release in releases:
        if release["draft"] or release["prerelease"]:
            continue
        if required.issubset(asset["name"] for asset in release["assets"]):
            return release
    raise ValueError("No stable desktop release found")


def publish(site, template):
    packages = set(re.findall(r"@SIZE:([\w.-]+)@", template))
    optional = set(re.findall(r"@OPTIONAL:([\w.-]+)@", template))
    required = packages - optional
    if not required or "@VERSION@" not in template:
        raise ValueError("Expected the Astro release template")
    release = desktop_release(required)
    version = release["tag_name"]
    if not re.fullmatch(r"v[0-9][0-9A-Za-z.+-]*", version):
        raise ValueError(f"Unexpected release tag: {version}")

    mirror = f"https://giligili.wenmou.ccwu.cc/releases/{version}"
    assets = {asset["name"]: asset for asset in release["assets"]}
    template = re.sub(
        r"@OPTIONAL:([\w.-]+)@(.*?)@END@",
        lambda match: match[2] if match[1] in assets else "",
        template,
        flags=re.DOTALL,
    )
    names = sorted(packages.intersection(assets))
    date = datetime.fromisoformat(release["published_at"]).astimezone(ZoneInfo("Asia/Shanghai")).date()
    html = template.replace("@VERSION@", version).replace("@DATE@", str(date)).replace("@MIRROR@", mirror)
    checksums = []
    for name in names:
        asset = assets[name]
        digest = re.fullmatch(r"sha256:([0-9a-f]{64})", asset["digest"] or "")
        if not digest or asset["size"] <= 0:
            raise ValueError(f"Incomplete release asset: {name}")
        html = html.replace(f"@SIZE:{name}@", f"{asset['size'] / (1024 * 1024):.1f}")
        checksums.append(f"{digest[1]}  {name}\n")

    manifest = site / "releases" / version / "SHA256SUMS"
    index = site / "index.html"
    sums = "".join(checksums)
    if index.exists() and index.read_text() == html and manifest.exists() and manifest.read_text() == sums:
        return

    for name in names:
        request = Request(f"{mirror}/{name}", headers={
            "User-Agent": "GiliGili-Release-Publisher/1.0",
            "Range": "bytes=0-0", "Referer": "https://giligili.wenmou.top/",
        })
        with urlopen(request, timeout=20) as response:
            size = assets[name]["size"]
            if response.status == 206:
                ready = response.headers.get("Content-Range") == f"bytes 0-0/{size}"
            else:
                ready = response.status == 200 and response.headers.get("Content-Length") == str(size)
            if not ready or not response.read(1):
                raise ValueError(f"Mirror is not ready: {name}")

    write_changed(manifest, sums)
    write_changed(index, html)


if __name__ == "__main__":
    publish(Path(sys.argv[1]), Path(__file__).with_name("index.html").read_text())
