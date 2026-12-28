import json
import runpy
import tempfile
import unittest
from contextlib import nullcontext, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import Mock, call, patch

capture = runpy.run_path(str(Path(__file__).with_name("screenshots")))
select = capture["select"]
wait_ready = capture["wait_ready"]
emulator = capture["emulator"]


class AndroidScreenshots(unittest.TestCase):
    def test_account_variant_filters_guest_and_personal_pages(self):
        registry = json.loads(Path(__file__).with_name("screenshot-ids.json").read_text())["pages"]
        guest = select(registry, "all", [], False)
        personal = select(registry, "all", [], False, True)
        for device in ("phone", "tablet"):
            public_ids = {page["id"] for page in guest[device]}
            private_ids = {page["id"] for page in personal[device]}
            self.assertEqual(public_ids - private_ids, {"M001", "P056"})
            self.assertTrue({"P086", "P090", "P091", "P092", "P139"} <= private_ids - public_ids)
            self.assertTrue({"P067", "P068", "P069", "P071"} <= public_ids & private_ids)
        with self.assertRaises(ValueError):
            select(registry, "all", ["P139"], False)
        with self.assertRaises(ValueError):
            select(registry, "all", ["P056"], False, True)

    def test_account_mismatch_aborts_before_capture(self):
        for status in ("account-required", "account-error"):
            adb = Mock(return_value=f"current phone {status}")
            with patch.dict(wait_ready.__globals__, adb=adb), self.assertRaises(RuntimeError):
                wait_ready("serial", "current", "phone")

    def test_signed_batch_never_installs_on_a_running_device(self):
        for serial in ("emulator-5584", capture["SIGNED_SERIAL"]):
            adb = Mock(return_value=f"{serial}\tdevice")
            with (
                patch.dict(wait_ready.__globals__, adb=adb),
                self.assertRaises(RuntimeError),
                emulator("phone", Path("."), True),
            ):
                self.fail("unexpected running emulator")
            adb.assert_called_once_with("devices")

    @patch("subprocess.run")
    @patch("subprocess.Popen")
    def test_signed_capture_retries_boot_timeout_in_readonly_instance(self, popen, run):
        serial = capture["SIGNED_SERIAL"]
        adb = Mock(side_effect=["", f"{serial}\tdevice", "GiliGiliPhone", "package:base.apk", "", "Success"])
        launch = Mock(side_effect=[TimeoutError(), "ready"])
        popen.return_value.poll.return_value = None
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.dict(wait_ready.__globals__, adb=adb, launch=launch),
            emulator("phone", Path(tmp), True) as session,
        ):
            self.assertEqual(session, serial)
            self.assertEqual(popen.call_args.args[0], [capture["DEV"], "avd", "phone", "readonly"])
            self.assertEqual(launch.call_count, 2)
            adb.assert_called_with("-s", serial, "install", "-r", capture["SIGNED_APK"], timeout=120)
        popen.return_value.terminate.assert_called_once()

    def test_targets_combine_groups_and_ids_only_on_supported_devices(self):
        pages = {
            "P041": ["browse", "首页/推荐", "home"],
            "P042": ["browse", "首页/热门", "popular"],
            "M001": ["library", "我的/游客", "mine", "phone"],
        }
        plan = select(pages, "all", ["browse", "p041", "M001"], False)
        self.assertEqual([p["id"] for p in plan["phone"]], ["P041", "P042", "M001"])
        self.assertEqual([p["id"] for p in plan["tablet"]], ["P041", "P042"])
        with self.assertRaises(ValueError):
            select(pages, "tablet", ["P041", "M001"], False)

    def test_previous_launch_and_wrong_form_factor_cannot_pass(self):
        adb = Mock(return_value="previous phone ready\ncurrent phone loading")
        with patch.dict(wait_ready.__globals__, adb=adb):
            self.assertEqual(wait_ready("serial", "current", "phone"), "loading")
            with self.assertRaisesRegex(RuntimeError, "期望 tablet"):
                wait_ready("serial", "current", "tablet")

    def test_batch_reports_failed_page_and_keeps_next_device(self):
        collect = capture["collect"]
        plan = select({"P041": ["browse", "首页/推荐", "home"]}, "all", [], False)

        def take(run, device, serial, page):
            if device == "phone":
                raise RuntimeError("截图应用未在前台")
            page.update(status="empty", file="tablet.png")

        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(StringIO()):
            archive = Path(tmp)
            with patch.dict(
                collect.__globals__,
                ARCHIVE=archive,
                APK=Path(__file__),
                emulator=lambda device, run: nullcontext(device),
                capture=take,
            ):
                self.assertEqual(collect(plan, True), 1)
            batch = next(archive.iterdir())
            phone, tablet = json.loads((batch / "manifest.json").read_text())["pages"]
            self.assertEqual(phone["status"], "failed")
            self.assertEqual(phone["reason"], "截图应用未在前台")
            self.assertEqual(tablet["status"], "empty")
            self.assertIn('href="tablet.png"', (batch / "index.html").read_text())

    @patch("time.sleep")
    @patch("subprocess.run")
    def test_interruption_restores_reused_emulator(self, run, sleep):
        adb = Mock(
            side_effect=["emulator-5588\tdevice", "GiliGiliTablet", "Success", "1", "null", "", "", ""]
        )
        with (
            patch.dict(wait_ready.__globals__, adb=adb),
            self.assertRaises(KeyboardInterrupt),
            emulator("tablet", Path(".")),
        ):
            raise KeyboardInterrupt
        shell = ("-s", "emulator-5588", "shell")
        self.assertEqual(
            adb.call_args_list[-3:],
            [
                call(*shell, "am", "force-stop", capture["PACKAGE"]),
                call(*shell, "settings", "delete", "system", "user_rotation"),
                call(*shell, "settings", "put", "system", "accelerometer_rotation", "1"),
            ],
        )


if __name__ == "__main__":
    unittest.main()
