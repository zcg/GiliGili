import json
import unittest
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import release


class PublishTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.site = Path(directory.name)
        self.index = self.site / "index.html"
        root = Path(__file__).resolve().parent
        self.required = (root.parent / ".github/desktop-installers").read_text().splitlines()
        self.assets = [
            {"name": name, "size": 1048576, "digest": "sha256:" + "a" * 64}
            for name in self.required
        ]
        self.desktop = {
            "tag_name": "v1.2.3", "published_at": "2026-01-02T19:00:00Z",
            "draft": False, "prerelease": False, "assets": self.assets,
        }
        self.template = (root / "dist-template/index.html").read_text()

    def fetch(self, request, timeout):
        if isinstance(request, str):
            latest = dict(self.desktop, tag_name="v2.0.0", assets=[])
            data = latest if request.endswith("/latest") else [
                latest, dict(self.desktop, tag_name="v1.2.4-beta", prerelease=True), self.desktop,
            ]
            return BytesIO(json.dumps(data).encode())
        reply = BytesIO(b"x")
        reply.status = 206
        reply.headers = {"Content-Range": "bytes 0-0/1048576"}
        return reply

    def publish(self):
        with patch.object(release, "urlopen", self.fetch):
            release.publish(self.site, self.template)

    def test_latest_complete_desktop_release(self):
        self.publish()
        html = self.index.read_text()
        self.assertIn("2026-01-03", html)
        self.assertNotIn("@SIZE:", html)
        self.assertNotIn("@OPTIONAL:", html)
        self.assertNotIn("giligili-linux-x64.flatpak", html)
        sums = (self.site / "releases/v1.2.3/SHA256SUMS").read_text()
        self.assertEqual(sums, "".join("a" * 64 + f"  {name}\n" for name in sorted(self.required)))
        for name in self.required:
            self.assertIn(f"/releases/v1.2.3/{name}", html)

    def test_incomplete_mirror_keeps_previous_publication(self):
        self.index.write_text("previous")
        self.assets[-1]["size"] += 1
        with self.assertRaisesRegex(ValueError, "Mirror is not ready"):
            self.publish()
        self.assertEqual(self.index.read_text(), "previous")
        self.assertFalse((self.site / "releases/v1.2.3/SHA256SUMS").exists())
