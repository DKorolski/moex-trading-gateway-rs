"""Real local fork/fsync boundaries; root ownership is mocked, not native proof."""
import json,os,stat,tempfile,time,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import common as c,containment,redis_io,soak_analysis

class WorkerCompletion(unittest.TestCase):
    def run_worker(self,point='success'):
        with tempfile.TemporaryDirectory(prefix='finam-export-boundary-') as d:
            root=Path(d);target=root/'redis-after-md-stop.json';worker=root/'snapshot-worker.json';completion=root/'snapshot-completion.json'
            at=c.now();offset=at-time.monotonic_ns()//1000000
            t=dict(run_id=c.RUN,boot_id='synthetic-local-only',redis_stop_ms=at+5000,wall_mono_offset_ms=offset)
            (root/'stop-policy.json').write_bytes(c.enc(dict(timing=t)))
            witness=dict(observed_at_ms=at-1);api=SimpleNamespace(DATA=root,load=c.load)
            real_fsync=os.fsync;original=containment._snapshot
            def fsync(fd):
                after_rename=target.exists() and not worker.exists() and stat.S_ISDIR(os.fstat(fd).st_mode)
                if after_rename and point=='after_rename_before_fsync_error':raise OSError('synthetic directory fsync error')
                if after_rename and point=='after_rename_before_fsync_timeout':time.sleep(2)
                return real_fsync(fd)
            def save(path,value,mode=0o600,**kw):
                path=Path(path)
                if path.name=='snapshot-worker.json' and point=='after_fsync_before_worker_receipt_error':raise OSError('synthetic worker receipt error')
                raw=value if isinstance(value,bytes) else c.enc(value)
                with path.open('xb') as f:
                    path.chmod(mode);f.write(raw);f.flush()
                    if path.name=='snapshot-completion.json' and point=='completion_record_timeout':time.sleep(2)
                    fsync(f.fileno())
                fd=os.open(path.parent,os.O_RDONLY|os.O_DIRECTORY)
                try:fsync(fd)
                finally:os.close(fd)
            def child(*args):
                original(*args)
                if point=='after_worker_receipt_before_exit_error':raise SystemExit(9)
                if point=='after_worker_receipt_before_exit_timeout':time.sleep(2)
            with patch.object(containment,'save',side_effect=save),patch.object(containment,'trusted',side_effect=lambda p:Path(p).read_bytes()),\
                 patch.object(containment.os,'fsync',side_effect=fsync),patch.object(containment,'_snapshot',side_effect=child),\
                 patch.object(redis_io,'public_snapshot',side_effect=lambda:dict(captured_at_ms=c.now(),synthetic=True)):
                saved=containment.snapshot_bounded(api,time.monotonic()+.6,witness)
            facts=dict(saved=saved,snapshot=target.exists(),worker=worker.exists(),completion=completion.exists())
            if saved:
                raw=target.read_bytes();snap=c.decode(raw);stop=dict(roles=dict(md=dict(witness=witness,snapshot_saved=True)))
                proof=soak_analysis.export_completion(root,t,stop,snap,raw)
                self.assertEqual(proof['snapshot_sha256'],c.sha(raw));self.assertTrue(proof['completed_before_redis_dispatch'])
                self.assertEqual(worker.stat().st_mode&0o777,0o600);self.assertEqual(completion.stat().st_mode&0o777,0o600)
            return facts
    def test_exit0_parent_receipt_binds_durable_file_hash(self):
        facts=self.run_worker();self.assertEqual(facts,dict(saved=True,snapshot=True,worker=True,completion=True))
    def test_after_rename_before_directory_fsync_error_no_credit(self):
        facts=self.run_worker('after_rename_before_fsync_error');self.assertTrue(facts['snapshot']);self.assertFalse(facts['saved']);self.assertFalse(facts['completion'])
    def test_after_rename_before_directory_fsync_timeout_no_credit(self):
        facts=self.run_worker('after_rename_before_fsync_timeout');self.assertTrue(facts['snapshot']);self.assertFalse(facts['saved'])
    def test_after_fsync_before_worker_receipt_failure_no_credit(self):
        facts=self.run_worker('after_fsync_before_worker_receipt_error');self.assertTrue(facts['snapshot']);self.assertFalse(facts['saved'])
    def test_after_worker_receipt_before_exit_failure_no_credit(self):
        facts=self.run_worker('after_worker_receipt_before_exit_error');self.assertTrue(facts['worker']);self.assertFalse(facts['saved']);self.assertFalse(facts['completion'])
    def test_after_worker_receipt_before_exit_timeout_no_credit(self):
        facts=self.run_worker('after_worker_receipt_before_exit_timeout');self.assertTrue(facts['worker']);self.assertFalse(facts['saved'])
    def test_visible_parent_receipt_before_its_fsync_no_credit(self):
        facts=self.run_worker('completion_record_timeout');self.assertTrue(facts['completion']);self.assertFalse(facts['saved'])

if __name__=='__main__':unittest.main()
