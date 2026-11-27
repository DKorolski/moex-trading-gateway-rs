"""Paired GC regression and fail-closed root receipt checks; no native claims."""
import copy,json,tempfile,time,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import common as c,exit_witness as ew,containment,units,test_exit_support as support
import test_execution as base

def fixture(**kwargs):
    case=base.Procedure();case.setUp();return case.fixture_result(**kwargs)
def gc(raw):
    # Exact zero-field pattern observed after STOP on systemd255, 27-Nov R0.
    raw.update(ActiveState='inactive',MainPID='0',ControlPID='0',Job='',ExecMainPID='0',
        ExecMainStartTimestampMonotonic='0',ExecMainExitTimestampMonotonic='0',ExecMainCode='0',ExecMainStatus='0',InvocationID='',Result='success')

class Receipt(unittest.TestCase):
    def setUp(self):
        self.t=c.timing(c.contract(),c.ms('2026-11-27T15:30:00Z'))
        end=(self.t['hard_deadline_ms']-self.t['wall_mono_offset_ms'])*1000
        state=dict(ExecMainPID='100',ExecMainExitTimestampMonotonic=str(end-10000),Result='success',
            ExecMainCode='1',ExecMainStatus='0',InvocationID='1'*32)
        self.policy,self.owner,self.intent,self.start,self.value,self.raw=support.receipt('md',self.t,state)
    def validate(self,value=None):return ew.validate(value or self.value,'md',self.t,self.policy,self.owner,self.intent,self.start)
    def test_valid_main_exit_is_not_a_subtree_empty_claim(self):
        facts=self.validate();self.assertEqual(facts['provenance'],'root_exec_stop_post')
        self.assertNotIn('subtree_empty',self.value);self.assertEqual(self.value['manager_state']['ControlPID'],'900')
    def test_identity_mismatch_rejected(self):
        for field,value in [('schema','wrong'),('run_id','old'),('role','redis'),('boot_id','old'),('unit','legacy'),
                            ('unit_sha256','other'),('manifest_sha256','other'),('intent_id','other'),('invocation_id','2'*32)]:
            with self.subTest(field=field),self.assertRaises(c.Hold):self.validate(dict(self.value,**{field:value}))
    def test_manager_pid_invocation_start_or_unit_mismatch_rejected(self):
        for field,value in [('ExecMainPID','101'),('InvocationID','2'*32),('ExecMainStartTimestampMonotonic','1'),
                            ('FragmentPath','/etc/systemd/system/legacy.service'),('DropInPaths','override'),('User','other'),
                            ('MainPID','100'),('ActiveState','active'),('ControlPID','901'),('ControlGroup','/system.slice/other.service')]:
            v=copy.deepcopy(self.value);v['manager_state'][field]=value
            with self.subTest(field=field),self.assertRaises(c.Hold):self.validate(v)
    def test_collector_root_no_cap_nnp_and_own_cgroup_required(self):
        for edit in [dict(collector_uid=999),dict(collector_pid=True),dict(collector_pid=901),dict(collector_nnp=0),
                     dict(collector_cgroup='/system.slice/other.service'),dict(collector_caps=dict(CapEff=1,CapPrm=0,CapInh=0,CapAmb=0))]:
            with self.subTest(edit=edit),self.assertRaises(c.Hold):self.validate(dict(self.value,**edit))
    def test_actual_exit_environment_must_match_manager(self):
        for edit in [dict(EXIT_CODE=''),dict(EXIT_STATUS='1'),dict(EXIT_CODE='killed',EXIT_STATUS='KILL'),dict(SERVICE_RESULT='timeout')]:
            v=copy.deepcopy(self.value);v['exit_environment'].update(edit)
            with self.subTest(edit=edit),self.assertRaises(c.Hold):self.validate(v)
    def test_missing_start_eligibility_not_reconstructed_from_owner(self):
        for edit in [dict(qualification_eligible=False),dict(at_ms=self.t['start_before_ms']),dict(intent_id='foreign'),dict(mono_us=1)]:
            with self.subTest(edit=edit),patch.dict(self.start,edit),self.assertRaises(c.Hold):self.validate()
    def test_clock_and_causal_order_required(self):
        for edit in [dict(observed_at_ms=self.value['observed_at_ms']+101),dict(observed_mono_us=1)]:
            with self.subTest(edit=edit),self.assertRaises(c.Hold):self.validate(dict(self.value,**edit))
    def test_reader_never_falls_back_to_untrusted_file_or_journal(self):
        with patch.object(ew,'trusted',side_effect=c.Hold('PRIVATE_FILE')):
            with self.assertRaises(c.Hold):ew.read_evidence(Path('/unused'),'md',self.t)
    def test_root_hook_retains_sandbox_and_does_not_grant_main_caps(self):
        for role in ['md','redis']:
            body=units.services()[c.unit(role)]
            self.assertIn('ExecStopPost=!/usr/bin/python3',body);self.assertNotIn('ExecStopPost=+',body)
            self.assertIn('CapabilityBoundingSet=\n',body);self.assertIn('NoNewPrivileges=yes',body)
            self.assertIn('ProtectSystem=strict',body);self.assertIn('CollectMode=inactive',body)
            self.assertIn('ReadWritePaths='+str(c.DATA/'exit'),body)
    def capture(self,persist):
        import md_operator
        with tempfile.TemporaryDirectory() as name:
            root=Path(name);state={k:self.value['manager_state'][k] for k in ['ExecMainPID','ExecMainExitTimestampMonotonic','Result','ExecMainCode','ExecMainStatus','InvocationID']}
            support.write(root,'md',self.t,state);(root/'exit/exit-md.json').unlink()
            status='NoNewPrivs:\t1\n'+''.join(k+':\t0000000000000000\n' for k in ['CapEff','CapPrm','CapInh','CapAmb'])
            def path(value):
                if str(value)=='/proc/self/status':return SimpleNamespace(read_text=lambda:status)
                if str(value)=='/proc/self/cgroup':return SimpleNamespace(read_text=lambda:'0::/system.slice/'+c.unit('md'))
                return Path(value)
            calls=[]
            def reader(p):calls.append(('read',Path(p).name));return Path(p).read_bytes()
            def writer(p,v,end):
                calls.append(('persist',Path(p).name))
                if persist:Path(p).write_bytes(c.enc(v))
                return persist
            with patch.object(ew,'B',root),patch.object(ew,'INSTALL',root),patch.object(ew,'DATA',root),patch.object(ew,'Path',side_effect=path),\
                 patch.object(ew,'trusted',side_effect=reader),patch.object(ew,'boot',return_value=self.t['boot_id']),\
                 patch.object(ew.os,'geteuid',return_value=0),patch.object(ew.os,'getpid',return_value=900),\
                 patch.object(ew,'now',return_value=self.value['observed_at_ms']),patch.object(ew.time,'monotonic_ns',return_value=self.value['observed_mono_us']*1000),\
                 patch.dict(ew.os.environ,dict(self.value['exit_environment'],INVOCATION_ID=self.owner['InvocationID'])),\
                 patch.object(md_operator,'verify_own',return_value=self.value['manager_state']),patch.object(containment,'record',side_effect=writer):
                if persist:ew.capture('md')
                else:
                    with self.assertRaises(c.Hold):ew.capture('md')
            return calls
    def test_capture_persists_then_rereads_and_never_reads_credentials(self):
        calls=self.capture(True);self.assertLess(calls.index(('persist','exit-md.json')),calls.index(('read','exit-md.json')))
        self.assertFalse(any('secret' in name or 'private' in name for _,name in calls))
    def test_failed_or_hung_persist_is_not_reported_success(self):
        calls=self.capture(False);self.assertNotIn(('read','exit-md.json'),calls)

class Outcome(unittest.TestCase):
    def test_gc_zero_fields_do_not_erase_durable_exit_or_data(self):
        def extra(root,t,states):
            for s in states.values():gc(s)
        result=fixture(extra=extra)
        self.assertEqual(result['status'],'BOUNDED_MD_SMOKE_OBSERVED');self.assertTrue(result['hard_deadline_proven'])
        self.assertEqual(result['raw_manager_states']['md']['ExecMainPID'],'0')
        self.assertEqual(result['exit_facts']['md']['ExecMainPID'],'100')
        self.assertTrue(all(v['m1_ws_observed']==1 and v['observed_interval_proven'] for v in result['instruments'].values()))
    def test_gc_without_durable_receipt_stays_unknown_not_zero_bars_or_pass(self):
        def extra(root,t,states):
            for role,s in states.items():gc(s);(root/'exit'/('exit-'+role+'.json')).unlink()
        result=fixture(extra=extra);self.assertEqual(result['status'],'HOLD_OR_PARTIAL');self.assertFalse(result['hard_deadline_proven'])
        self.assertNotIn('MD_NOT_STARTED',result['issues']);self.assertIsNone(result['exit_facts']['md'])
        self.assertTrue(all(v['m1_ws_observed'] is None and v['m1_ws_retained']==1 for v in result['instruments'].values()))
    def test_changed_receipt_cannot_reuse_predeadline_sha(self):
        def extra(root,t,states):
            p=root/'exit/exit-md.json';v=json.loads(p.read_bytes());v['observed_at_ms']+=1;p.write_bytes(c.enc(v))
        result=fixture(extra=extra);self.assertFalse(result['hard_deadline_proven'])
        self.assertIn('MD_PREDEADLINE_EMPTY_WITNESS_MISSING',result['issues'])
    def test_exit_receipt_after_empty_witness_cannot_be_credited(self):
        def extra(root,t,states):
            for n in ['stop.json','emergency.json']:
                p=root/n;v=json.loads(p.read_bytes())
                for item in v['roles'].values():item['witness']['observed_mono_us']-=10000
                p.write_bytes(c.enc(v))
        result=fixture(extra=extra);self.assertFalse(result['hard_deadline_proven'])
    def test_missing_no_job_or_nonempty_subtree_stays_unproven(self):
        for change in [dict(pending_job=4),dict(subtree_empty=False),dict(control_pid=42)]:
            def extra(root,t,states):
                for n in ['stop.json','emergency.json']:
                    p=root/n;v=json.loads(p.read_bytes());v['roles']['md']['witness'].update(change);p.write_bytes(c.enc(v))
            with self.subTest(change=change):self.assertFalse(fixture(extra=extra)['hard_deadline_proven'])
    def test_post_hook_failure_cannot_be_hidden_by_main_exit_zero(self):
        def extra(root,t,states):states['md']['Result']='timeout'
        result=fixture(extra=extra);self.assertIn('MD_NONZERO_OR_FORCED_EXIT',result['issues']);self.assertFalse(result['hard_deadline_proven'])
    def test_foreign_current_unit_is_not_reconstructed_from_exit_receipt(self):
        def extra(root,t,states):gc(states['md']);states['md']['FragmentPath']='/etc/systemd/system/foreign.service'
        result=fixture(extra=extra);self.assertEqual(result['status'],'HOLD_OR_PARTIAL')
        self.assertEqual(result['exit_evidence_errors']['md'],'EXIT_CURRENT_UNIT_IDENTITY')
    def test_root_reader_does_not_forge_receipt_when_missing(self):
        api=SimpleNamespace(terminal=lambda r,s:True,verify_own=lambda r,b:s,
            load=lambda p:dict(timing={},unit_sha256={'md':'pin'}),DATA=Path('/unused'))
        s=dict(ActiveState='inactive',MainPID='0',ControlPID='0',Job='',InvocationID='')
        with patch.object(ew,'read_evidence',side_effect=FileNotFoundError),patch.object(containment,'boot',return_value='b'):
            proof=containment._proof(api,'md',s,c.Budget(time.monotonic()+1))
        self.assertTrue(proof['subtree_empty']);self.assertIsNone(proof['exit_facts']);self.assertIsNone(proof['exit_witness_sha256'])

if __name__=='__main__':unittest.main()
