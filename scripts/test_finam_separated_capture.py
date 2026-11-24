"""Pure/fixture controls only, not Linux/systemd/root qualification."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import finam_separated_capture as c

class CollectorControls(unittest.TestCase):
    def setUp(self):
        self.start = dict(schema="finam.shadow.separated-capture-start.v1",
            expected_identity={"capture_kind":"native_systemd"}, observer_pid=123,
            observer_uid=999, unit="fixture.service", invocation_id="a"*32,
            cgroup="/system.slice/fixture.service", boot_id="b"*36,
            anchor_at_ms=1000, anchor_mono_us=1000000, hard_exit_deadline_ms=3000)
        self.start["main_start_mono_us"] = 999000
        self.start["expected_identity"]["collector_sha256"] = c.digest(Path(c.__file__).read_bytes())
        self.info = dict(InvocationID="a"*32,ExecMainPID="123", MainPID="0",ControlPID="0",
            ActiveState="inactive",ExecMainCode="1",ExecMainStatus="2",
            ExecMainExitTimestampMonotonic="1100000")
        self.info["ExecMainStartTimestampMonotonic"]="999000"
        self.messages = [dict(_SYSTEMD_INVOCATION_ID="a"*32,_PID="123",
            MESSAGE=json.dumps(dict(schema="finam.shadow.separated-entry-result.v1")))]

    def call(self, populated=False):
        class Cgroup:
            def exists(self): return True
            def __truediv__(self, name): return self
            def read_text(self): return "populated 1\n" if populated else "populated 0\n"
        with patch.object(c,"protected",side_effect=lambda p,*a:Path(p)), \
             patch.object(c,"read",return_value=c.encoded(self.start)), \
             patch.object(c,"boot",return_value="b"*36), \
             patch.object(c,"show",return_value=self.info), \
             patch.object(c,"exit_realtime_us",return_value=(4000000 if int(self.info["ExecMainExitTimestampMonotonic"])>3000000 else 1100000)), \
             patch.object(c,"cgroup_path",return_value=Cgroup()), \
             patch.object(c.time,"time_ns",return_value=1100000000), \
             patch.object(c.time,"monotonic_ns",return_value=1100000000), \
             patch.object(c.subprocess,"check_output",return_value=b"\n".join(c.encoded(x) for x in self.messages)), \
             patch.object(c,"write_new",return_value="f"*64) as output:
            result = c.finish(Path("/declared-fixture"))
            return result, output.call_args.args[1]

    def test_actual_fields_from_independent_backend_not_observer_record(self):
        result, capture = self.call()
        self.assertEqual(result["capture_sha256"], "f"*64)
        self.assertEqual(capture["observer_pid"],123)
        self.assertEqual(capture["actual_exit"],2)
        self.assertEqual(capture["exited_at_ms"],1100)
        self.assertEqual(capture["collector_uid"],0)

    def test_bad_exit_or_signal_refuses(self):
        for key, value in (("ExecMainStatus","0"),("ExecMainCode","2"),("MainPID","123"),
                           ("ControlPID","124"),("ActiveState","active")):
            original = copy.deepcopy(self.info)
            self.info[key] = value
            with self.assertRaises(ValueError): self.call()
            self.info = original

    def test_populated_cgroup_refuses(self):
        with self.assertRaises(ValueError): self.call(populated=True)

    def test_wrong_invocation_pid_and_late_exit_refuse(self):
        for key, value in (("InvocationID","c"*32),("ExecMainPID","456"),
                           ("ExecMainExitTimestampMonotonic","4000000")):
            original = copy.deepcopy(self.info)
            self.info[key] = value
            with self.assertRaises(ValueError): self.call()
            self.info = original

    def test_missing_duplicate_and_foreign_stdout_refuse(self):
        for messages in ([], self.messages*2, [dict(self.messages[0],_PID="456")]):
            original=self.messages
            self.messages=messages
            with self.assertRaises(ValueError): self.call()
            self.messages=original

    def test_expected_pin_checked_before_backend(self):
        with patch.object(c,"read",return_value=b"{}"),patch.object(c,"show") as show:
            with self.assertRaises(ValueError): c.start("file","0"*64,"fixture.service",2000,Path("out"))
            show.assert_not_called()

    def test_unprotected_path_is_not_trusted(self):
        with tempfile.TemporaryDirectory() as root:
            path=Path(root)/"capture.json"
            path.write_text("{}")
            with self.assertRaises(ValueError): c.protected(path)

    def test_main_does_not_offer_start_stop_or_privilege_bypass(self):
        with patch.object(c.os,"geteuid",return_value=999):
            with self.assertRaises(ValueError): c.main(["finish","/ignored"])

if __name__=="__main__": unittest.main()
