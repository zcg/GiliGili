import runpy
import unittest
from pathlib import Path

capture = runpy.run_path(str(Path(__file__).with_name("screenshots")))


class CaptureTests(unittest.TestCase):
    def test_offline_catalog_resolves_all_targets_and_dependencies(self):
        groups = capture["sources"](False, True)
        entries = list(capture["catalog"](False, True))
        self.assertEqual(len(entries), len({code for code, *_ in entries}))
        self.assertEqual(set(groups), {path for _, path, *_ in capture["PAGES"].values()})
        self.assertTrue(set(groups.values()) <= set(capture["GROUPS"]))
        for code, _, _, paths in entries:
            self.assertTrue(set(paths) <= groups.keys(), code)
            if code.startswith("P"):
                self.assertTrue(capture["climb"](code) <= groups.keys(), code)

    def test_samples_cannot_be_published_as_real_accounts(self):
        frame = {"controls": [], "sample_account": True}
        for signed_in in (True, False):
            with self.assertRaises(ValueError):
                capture["page_index"]({"设置/账号": frame}, ["settings"], signed_in)

    def test_target_state_requires_its_controls_and_finished_loading(self):
        def status(path, item):
            pages = capture["page_index"]({path: item}, capture["GROUPS"], fixed=True)
            return next(p["status"] for p in pages if p["id"] == path)

        for path, labels in capture["FIXED_LABELS"].items():
            frame = {"controls": [{"label": label} for label in labels]}
            self.assertEqual(status(path, frame), "captured", path)
            self.assertEqual(status(path, dict(frame, refreshing=True)), "failed", path)
            self.assertEqual(status(path, dict(frame, controls=[])), "failed", path)
