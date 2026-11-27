"""Paired boundary regressions; all manager/provider operations mocked."""
import copy,json,subprocess,tempfile,time,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import common as c,containment,service_gate,analysis
import test_execution as base
op=base.op
def fixture(**kwargs):
    case=base.Procedure();case.setUp();return case.fixture_result(**kwargs)

class R1(unittest.TestCase):
    def test_expired_window_no_intent_and_zero_start_commands(self):
        with patch.object(op,'start_fence',side_effect=c.Hold('START_WINDOW_MISSED')),patch.object(op,'save') as save,patch.object(op,'cmd') as cmd:
            with self.assertRaises(c.Hold):op.start_own('md',{})
            save.assert_not_called();cmd.assert_not_called()
    def test_final_slow_preflight_fence_rejects_before_rpc(self):
        s=dict(MainPID='0',ControlPID='0',ExecMainPID='0',Job='0',ActiveState='inactive')
        with patch.object(op,'start_fence',side_effect=[1,1,1,c.Hold('START_WINDOW_MISSED')]),patch.object(op,'verify_own',return_value=s),\
             patch.object(op,'terminal',return_value=True),patch.object(op,'load',return_value={'unit_sha256':{'md':'pin'}}),\
             patch.object(op,'save'),patch.object(op,'revoke'),patch.object(op,'cmd') as cmd,patch.object(containment,'record',return_value=True):
            with self.assertRaises(c.Hold):op.start_own('md',dict(boot_id='b'))
            cmd.assert_not_called()
    def test_manager_delay_is_checked_in_service_gate(self):
        t=dict(boot_id='b',wall_mono_offset_ms=0,start_ms=1000,start_before_ms=2000,prepare_ms=0)
        p=dict(unit=c.unit('md'),boot_id='b',timing=t)
        service_gate.validate('md',p,1999,1999000,'b')
        with self.assertRaises(c.Hold):service_gate.validate('md',p,2000,2000000,'b')
    def test_service_gate_rechecks_after_hash_and_stdout_before_exec(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/'bin').mkdir();(root/'bin/finam-md-gateway').write_bytes(b'app')
            t=dict(boot_id='b',wall_mono_offset_ms=0,start_ms=1000,start_before_ms=2000,prepare_ms=0)
            p=dict(unit=c.unit('md'),boot_id='b',timing=t,intent_id='n')
            permit=root/'permit-md.json';permit.write_bytes(c.enc(p));permit.chmod(0o644)
            with patch.object(service_gate,'TMP',root),patch.object(service_gate,'INSTALL',root),patch.object(service_gate,'protected'),\
                 patch.object(service_gate,'contract',return_value={}),patch.object(service_gate,'ELF',c.sha(b'app')),\
                 patch.object(service_gate,'boot',return_value='b'),patch.object(service_gate,'now',side_effect=[1500,1500,2000]),\
                 patch.object(service_gate.time,'monotonic_ns',return_value=1500000000),patch.object(service_gate.sys,'argv',['gate','md']),\
                 patch.dict(service_gate.os.environ,{'INVOCATION_ID':'1'*32}),patch.object(service_gate.os,'execve') as execute:
                with self.assertRaises(c.Hold):service_gate.main()
                execute.assert_not_called()
    def test_pending_manager_job_with_zero_pid_is_not_terminal(self):
        self.assertFalse(c.terminal('md',dict(Job='42',ActiveState='activating',MainPID='0',ControlPID='0')))
        self.assertFalse(c.terminal('md',dict(Job='42',ActiveState='inactive',MainPID='0',ControlPID='0')))
    def test_systemd_empty_job_is_known_empty_not_missing(self):
        self.assertEqual(c.job_id({'Job':''}),0)
        with self.assertRaises(c.Hold):c.job_id({})
    def test_start_reply_loss_revokes_permit_and_preserves_uncertainty(self):
        s=dict(MainPID='0',ControlPID='0',ExecMainPID='0',Job='0',ActiveState='inactive')
        with patch.object(op,'start_fence',return_value=1),patch.object(op,'verify_own',return_value=s),\
             patch.object(op,'terminal',return_value=True),patch.object(op,'load',return_value={'unit_sha256':{'md':'pin'}}),\
             patch.object(op,'save'),patch.object(op,'revoke') as revoke,patch.object(op,'cmd',side_effect=c.Hold('COMMAND_UNAVAILABLE_OR_TIMEOUT')),\
             patch.object(containment,'record',return_value=True) as record:
            with self.assertRaises(c.Hold):op.start_own('md',dict(boot_id='b'))
            self.assertTrue(revoke.called);self.assertTrue(record.called)
    def test_late_owned_invocation_remains_stoppable(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/'intent-md.json').write_text('{}');unitfile=root/'unit';unitfile.write_bytes(b'unit')
            bootfile=root/'boot';bootfile.write_text('b')
            s=dict(FragmentPath=str(Path('/etc/systemd/system')/c.unit('md')),DropInPaths='',User='moex-signal-shadow',
                ExecMainPID='11',MainPID='11',ControlPID='0',Job='0',ActiveState='active',ExecMainStartTimestampMonotonic='999999',InvocationID='1'*32)
            def load(p):return {'unit_sha256':{'md':c.sha(b'unit')}} if p.name=='stop-policy.json' else {'boot_id':'b','unit_sha256':c.sha(b'unit'),'requested_mono_us':1,'intent_id':'n'}
            with patch.object(op,'DATA',root),patch.object(op,'state',return_value=s),patch.object(op,'load',side_effect=load),\
                 patch.object(op,'protected',return_value=unitfile),patch.object(op,'boot',return_value='b'),patch.object(op,'save'),patch.object(op.time,'monotonic_ns',return_value=2000000000):
                self.assertEqual(op.verify_own('md'),s) # no start-eligibility upper bound here
    def test_replaced_invocation_is_not_signalled(self):
        with patch.object(op,'verify_own',side_effect=c.Hold('REPLACED_INVOCATION')),patch.object(op,'revoke'),patch.object(op,'cmd') as command:
            r=containment.one_role(SimpleNamespace(**vars(op)),'md',True,time.monotonic()+1,Path('/unused'))
            self.assertFalse(r['contained']);command.assert_not_called()
    def test_emergency_roles_run_despite_first_verification_failure(self):
        def worker(api,role,emergency,end,directory):
            if role=='md':return dict(role=role,contained=False,status='HOLD_OWN_UNIT_BYTES',forced=False,logging_complete=False,witness=None)
            return dict(role=role,contained=True,status='CONTAINED',forced=False,logging_complete=True,witness={'role':role})
        with patch.object(containment,'one_role',side_effect=worker):
            r=containment.lanes(SimpleNamespace(),['md','redis'],True,time.monotonic()+1,Path('/unused'))
        self.assertFalse(r['md']['contained']);self.assertTrue(r['redis']['contained'])
    def test_hung_first_worker_cannot_prevent_second_resource(self):
        def worker(api,role,*args):
            if role=='md':time.sleep(2)
            return dict(role=role,contained=True,forced=False,logging_complete=True,witness={})
        start=time.monotonic()
        with patch.object(containment,'one_role',side_effect=worker):
            r=containment.lanes(SimpleNamespace(),['md','redis'],True,start+.2,Path('/unused'))
        self.assertLess(time.monotonic()-start,.7);self.assertTrue(r['redis']['contained']);self.assertFalse(r['md']['contained'])
    def test_command_timeout_is_clipped_to_absolute_remaining(self):
        with patch.object(c.subprocess,'run',return_value=subprocess.CompletedProcess([],0,b'',b'')) as command:
            c.cmd('systemctl','show','fixture',timeout=20,budget=c.Budget(time.monotonic()+.1))
            self.assertLessEqual(command.call_args.kwargs['timeout'],.1)
    def test_expired_budget_never_dispatches_command(self):
        with patch.object(c.subprocess,'run') as command:
            with self.assertRaises(c.Hold):c.cmd('systemctl','kill','fixture',budget=c.Budget(time.monotonic()-1))
            command.assert_not_called()
    def test_pending_own_start_job_cancelled_before_empty_witness(self):
        pending=dict(Job='17',ActiveState='activating',MainPID='0',ControlPID='0',ExecMainPID='0',InvocationID='')
        empty=dict(pending,Job='0',ActiveState='inactive')
        calls=[]
        def command(*args,**kwargs):calls.append(args);return subprocess.CompletedProcess([],0,b'',b'')
        api=SimpleNamespace(revoke=lambda r:None,verify_own=__import__('unittest').mock.Mock(side_effect=[pending,pending,empty,empty,empty]),
            terminal=lambda r,s:s['Job']=='0',cmd=command,load=lambda p:{'unit_sha256':{'md':'pin'}},DATA=Path('/unused'))
        with patch.object(containment,'record',return_value=True),patch.object(containment,'boot',return_value='b'):
            r=containment.one_role(api,'md',True,time.monotonic()+1,Path('/unused'))
        self.assertTrue(r['contained']);self.assertEqual(calls,[('systemctl','cancel','17')])
    def test_force_intent_persisted_before_signal_dispatch(self):
        sequence=[];active=dict(Job='0',ActiveState='active',MainPID='1',ControlPID='0',InvocationID='1'*32)
        empty=dict(active,MainPID='0',ActiveState='inactive')
        def command(*args,**kwargs):sequence.append('signal');return subprocess.CompletedProcess([],0,b'',b'')
        api=SimpleNamespace(revoke=lambda r:None,verify_own=__import__('unittest').mock.Mock(side_effect=[active,active,empty,empty]),
            terminal=lambda r,s:s['MainPID']=='0',cmd=command,load=lambda p:{'unit_sha256':{'md':'pin'}},DATA=Path('/unused'))
        def record(path,value,end):sequence.append(path.name);return True
        with patch.object(containment,'record',side_effect=record),patch.object(containment,'boot',return_value='b'):
            r=containment.one_role(api,'md',True,time.monotonic()+1,Path('/unused'))
        self.assertTrue(r['forced']);self.assertLess(sequence.index('md-signal-intent.json'),sequence.index('signal'))
    def test_missing_predeadline_witness_is_not_upgraded_by_late_capture(self):
        def extra(root,t,states):
            for n in ['stop.json','emergency.json']:
                v=json.loads((root/n).read_text())
                for x in v['roles'].values():x['witness']['observed_mono_us']=(t['hard_deadline_ms']-t['wall_mono_offset_ms'])*1000+5000000
                (root/n).write_text(json.dumps(v))
        r=fixture(extra=extra)
        self.assertFalse(r['hard_deadline_proven']);self.assertIn('MD_PREDEADLINE_EMPTY_WITNESS_MISSING',r['issues'])
    def test_forced_receipt_with_normal_main_exit_is_not_bounded(self):
        def extra(root,t,states):
            v=json.loads((root/'emergency.json').read_text());v['forced']=True;(root/'emergency.json').write_text(json.dumps(v))
        r=fixture(extra=extra)
        self.assertFalse(r['hard_deadline_proven']);self.assertEqual(r['status'],'HOLD_OR_PARTIAL')
    def test_old_ws_origin_is_not_current_live(self):
        def extra(root,t,states):
            p=root/'redis-after-md-stop.json';v=json.loads(p.read_text())
            for k,rows in v['streams'].items():
                if k.endswith(':m1'):
                    row=json.loads(rows[0][1]['payload']);row['open_ms']=t['start_ms']-60000;rows[0][1]['payload']=json.dumps(row)
            p.write_text(json.dumps(v))
        r=fixture(extra=extra);self.assertTrue(all(v['m1_ws_observed']==0 for v in r['instruments'].values()))
    def test_no_reconnect_or_rotation_due_is_not_invented_failure(self):
        def extra(root,t,states):
            p=root/'gateway.jsonl';rows=[json.loads(l) for l in p.read_bytes().splitlines()]
            for row in rows:
                if row['event']=='AUTH_READY':row['details']={'auth_generation':1,'expires_at_ms':t['hard_deadline_ms']+3600000}
            p.write_bytes(b'\n'.join(c.enc(r) for r in rows))
        r=fixture(extra=extra)
        self.assertTrue(all(v['auth_rotation']=='NOT_EXERCISED' and v['reconnect']=='NOT_EXERCISED' for v in r['instruments'].values()))
        self.assertEqual(r['status'],'BOUNDED_MD_SMOKE_OBSERVED')
    def test_timely_rest_m10_is_not_rejected_for_missing_ws_proof(self):
        def extra(root,t,states):
            p=root/'redis-after-md-stop.json';v=json.loads(p.read_text())
            for k,rows in v['streams'].items():
                if k.endswith(':m10'):
                    row=json.loads(rows[0][1]['payload']);row['proof']['kind']='rest';rows[0][1]['payload']=json.dumps(row)
            p.write_text(json.dumps(v))
        r=fixture(extra=extra);self.assertEqual(r['status'],'BOUNDED_MD_SMOKE_OBSERVED')
        self.assertTrue(all(v['m10_timely_rest']==1 for v in r['instruments'].values()))
if __name__=='__main__':unittest.main()
