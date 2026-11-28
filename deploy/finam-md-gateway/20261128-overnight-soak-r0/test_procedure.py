"""Local-only proposal tests; mocks never constitute installation or native proof."""
import importlib.util,json,tempfile,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import common as c,resource_observer as observer,operator_chain as chain

class Observer(unittest.TestCase):
    def test_passive_unit_no_network_or_container_caps(self):
        body=observer.unit_body(c.RUN,c.INSTALL,c.DATA,79200)
        for text in ['CapabilityBoundingSet=\n','NoNewPrivileges=yes','RestrictAddressFamilies=AF_UNIX','Restart=no','RuntimeMaxSec=79800s','MemoryMax=64M']:
            self.assertIn(text,body)
        self.assertNotIn('SYS_ADMIN',body);self.assertNotIn('NET_ADMIN',body)
        self.assertNotIn('ExecStopPost=',body);self.assertNotIn('WantedBy=',body)
        self.assertIn('ReadWritePaths='+str(c.DATA/'telemetry'),body)
    def test_namespace_and_duration_rejected(self):
        for run in ['../old-run','md-gateway-x y','x']:
            with self.assertRaises(AssertionError):observer.unit_body(run,'/opt/x','/var/lib/x',79200)
        with self.assertRaises(AssertionError):observer.unit_body(c.RUN,c.INSTALL,c.DATA,86401)
    def test_samples_file_sizes_not_private_contents(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);data=root/'data';data.mkdir();(data/'redis').mkdir();groups=root/'cgroup';groups.mkdir()
            (data/'gateway.jsonl').write_bytes(b'PUBLIC_LOG');(data/'redis'/'appendonly.aof').write_bytes(b'NOT_EXPORTED')
            (root/'meminfo').write_text('MemTotal: 1000 kB\nMemAvailable: 800 kB\n')
            row=observer.sample(c.RUN,data,groups,root/'meminfo');text=json.dumps(row)
            self.assertEqual(row['log_bytes']['gateway.jsonl'],10);self.assertEqual(row['aof_disk_bytes'],12)
            self.assertIsNone(row['log_bytes']['redis.log']);self.assertNotIn('NOT_EXPORTED',text)
            self.assertEqual(row['memory']['MemAvailable'],819200)
    def test_capped_aof_scan_never_claims_zero(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/'redis').mkdir();(root/'mem').write_text('MemAvailable: 1 kB\n')
            for n in range(258):(root/'redis'/str(n)).write_bytes(b'x')
            row=observer.sample(c.RUN,root,root/'none',root/'mem');self.assertFalse(row['aof_scan_complete']);self.assertIsNone(row['aof_disk_bytes'])

class Procedure(unittest.TestCase):
    def invoke(self,fail=False):
        events=[];expected=chain.body();config=c.contract()
        def command(*args,**kwargs):
            events.append(args)
            if args[:2]==('systemctl','show'):
                return SimpleNamespace(stdout=b'MainPID=0\nExecMainPID=0\nActiveState=inactive\nDropInPaths=\n')
            if args[:2]==('systemctl','start') and fail:raise c.Hold('SYNTHETIC_OBSERVER_START_REFUSAL')
            return SimpleNamespace(stdout=b'')
        with patch.object(c,'B',c.INSTALL),patch.object(c,'authority',side_effect=lambda value:events.append(('authority',value))),\
             patch.object(c,'contract',return_value=config),patch.object(chain.op,'require_official_calendar',side_effect=lambda *a:events.append(('OFFICIAL_VETO_CLEAR_FIXTURE',))),\
             patch.object(chain,'body',return_value=expected),patch.object(Path,'exists',return_value=True),\
             patch.object(c,'protected',return_value=SimpleNamespace(read_bytes=lambda:expected)),patch.object(c,'cmd',side_effect=command),\
             patch.object(c,'load',return_value=dict(start_ms=10000)),patch.object(c,'now',return_value=1000),patch.object(c,'save'),\
             patch.object(chain.op,'arm',side_effect=lambda:events.append(('SOURCE_GUARDS_ARMED',))),\
             patch.object(chain.op,'stop_owned',side_effect=lambda **kw:events.append(('OWN_ABORT',kw))):
            if fail:
                with self.assertRaises(c.Hold):chain.arm()
            else:chain.arm()
        return events
    def test_observer_after_source_guards_no_self_authorization(self):
        events=self.invoke();self.assertIn(('authority',True),events)
        start=next(i for i,e in enumerate(events) if e[:2]==('systemctl','start'))
        self.assertLess(events.index(('SOURCE_GUARDS_ARMED',)),start)
        self.assertEqual(events[start][2],observer.observer_unit(c.RUN))
    def test_failed_observer_cancels_only_own_launch_no_retry(self):
        events=self.invoke(True)
        self.assertEqual(sum(e[:2]==('systemctl','start') for e in events),1)
        self.assertIn(('systemctl','stop',c.unit('prepare').replace('.service','.timer')),events)
        self.assertIn(('OWN_ABORT',dict(abort=True)),events)
    def test_real_source_authority_not_waived(self):
        config=c.contract()
        with patch.object(c,'B',c.INSTALL),patch.object(c,'contract',return_value=config),patch.object(chain.op,'require_official_calendar'),patch.object(c,'authority',side_effect=c.Hold('NO_EXTERNAL_APPROVAL')),patch.object(chain.op,'arm') as arm:
            with self.assertRaises(c.Hold):chain.arm()
            arm.assert_not_called()

if __name__=='__main__':unittest.main()
