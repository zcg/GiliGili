import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import visual_review as review


class VisualReviewTests(unittest.TestCase):
    def test_baseline_separates_rendering_and_data(self):
        default = {"theme": "深色", "scale": 2, "viewport": "1360 × 900"}
        self.assertEqual(review.environment(default), review.environment(dict(default, fixture=False)))
        for variant in (
            {"theme": "浅色"},
            {"scale": 1},
            {"viewport": "980 × 740"},
            {"signed_in": True},
            {"fixture": "v1"},
        ):
            self.assertNotEqual(review.environment(default), review.environment(default | variant))
        self.assertFalse(review.stable(default, "首页/推荐"))
        fixed = dict(default, fixture="v1")
        self.assertTrue(review.stable(fixed, "首页/推荐"))
        self.assertTrue(review.stable(fixed, "播放/视频"))
        self.assertFalse(review.stable(fixed, "播放/画中画/悬停"))
        self.assertFalse(review.stable(fixed, "直播/直播间"))

    def test_semantic_colors_and_centered_spacing(self):
        parts = [
            {"id": name, "code": str(i), "page": "内容", "rect": [x, y, 32, h]}
            for i, (name, x, y, h) in enumerate(
                [("a", 0, 1, 40), ("b", 36, 0, 42), ("actions/clear", 76, 1, 40)]
            )
        ]
        sheet = {"id": "actions", "code": "S024", "parts": [p["id"] for p in parts]}
        m = {"scale": 2, "components": parts, "sheets": [sheet]}
        metrics = {p["code"]: {"height": p["rect"][3] / 2, "radius": 4, "fill": "#202020FF"} for p in parts}
        metrics["2"].update(radius=6, fill="#FF1111FF")

        def fields():
            return {issue["field"] for issue in review.consistency(m, metrics)[0]["issues"]}

        self.assertEqual(fields(), {"height", "radius"})
        sheet["id"] = "badge"
        self.assertIn("gap", fields())
        parts[-1]["page"] = "其他"
        self.assertNotIn("gap", fields())

    def test_partial_update_keeps_untouched_measurements(self):
        def part(code):
            return {
                "id": code,
                "code": code,
                "page": code,
                "page_code": "P" + code[1:],
                "rect": [10, 20, 50, 30],
                "crop": [8, 18, 54, 34],
                "state": "默认",
                "role": "Button",
                "file": code + ".png",
            }

        m = {
            "id": "now",
            "base": "then",
            "scale": 2,
            "updated": ["C001"],
            "components": [part("C001"), part("C002")],
            "pages": [],
            "sheets": [],
        }
        prior = {"C001": {"width": 24, "x": 0, "radius": 4, "fill": "#202020FF"}, "C002": {"width": 10}}
        quad = {
            "rect": [10, 20, 50, 30],
            "radius": [6] * 4,
            "fill": "#FFAA00FF",
            "border": 0,
            "stroke": "#00000000",
        }
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.object(review.subprocess, "check_output", return_value=b"{}") as run,
        ):
            pages = Path(tmp) / "now/pages"
            pages.mkdir(parents=True)
            (pages / "frames.jsonl").write_text(json.dumps({"path": "C001", "paint": [quad]}))
            report = review.analyze(Path(tmp), m, dict(m, id="then"), prior, "visual")
            jobs = json.loads(run.call_args.kwargs["input"])
        self.assertEqual([j["code"] for j in jobs], ["C001"])
        self.assertEqual(report["metrics"]["C002"], prior["C002"])
        self.assertEqual(set(report["changes"][0]["fields"]), {"width", "x", "radius", "fill"})
        self.assertEqual(jobs[0]["region"], [2, 2, 50, 30])
