import copy,importlib.util,tempfile,time,unittest
from pathlib import Path
from unittest.mock import patch
import common as c,exit_witness as ew,analysis,recovery_observation as recovery,readiness
from test_support import profile
from test_support import schedule
from test_exit_support import receipt
spec=importlib.util.spec_from_file_location('overnight_md_operator',Path(__file__).with_name('md_operator.py'))
op=importlib.util.module_from_spec(spec);spec.loader.exec_module(op)

class Safety(unittest.TestCase):
    def setUp(self):self.c=profile();self.t=c.timing(self.c,c.ms('2026-11-30T12:00:00Z'))
    def value(self):
        end=(self.t['hard_deadline_ms']-self.t['wall_mono_offset_ms'])*1000
        state=dict(ExecMainPID='123',ExecMainExitTimestampMonotonic=str(end-10000),Result='success',
            ExecMainCode='1',ExecMainStatus='0',InvocationID='1'*32)
        return receipt('md',self.t,state)
    def test_valid_exit_identity_and_separate_empty_witness_required(self):
        policy,owner,intent,start,value,raw=self.value()
        facts=ew.validate(value,'md',self.t,policy,owner,intent,start)
        self.assertEqual(facts['ExecMainStatus'],'0')
        with tempfile.TemporaryDirectory() as d:
            issues,proven=analysis.safety_evidence(Path(d),self.t,{'md':facts},{'md':dict(sha256=c.sha(c.enc(value)),receipt=value)})
            self.assertFalse(proven['md']);self.assertIn('MD_PREDEADLINE_EMPTY_WITNESS_MISSING',issues)
    def test_foreign_missing_or_privileged_receipt_refused(self):
        edits=[dict(run_id='foreign'),dict(boot_id='foreign'),dict(manifest_sha256='wrong'),dict(intent_id='foreign'),
               dict(collector_uid=999),dict(collector_nnp=0),dict(collector_pid=0),dict(invocation_id='2'*32),
               dict(collector_cgroup='/foreign'),dict(collector_caps=dict(CapEff=1,CapPrm=0,CapInh=0,CapAmb=0))]
        for edit in edits:
            policy,owner,intent,start,value,raw=self.value();value.update(edit)
            with self.subTest(edit=edit),self.assertRaises(c.Hold):ew.validate(value,'md',self.t,policy,owner,intent,start)
    def test_exit_environment_and_manager_must_agree(self):
        policy,owner,intent,start,value,raw=self.value();value['exit_environment']['EXIT_STATUS']='1'
        with self.assertRaises(c.Hold):ew.validate(value,'md',self.t,policy,owner,intent,start)
    def test_start_window_missed_never_writes_intent_or_calls_manager(self):
        with patch.object(op,'start_fence',side_effect=c.Hold('START_WINDOW_MISSED')),patch.object(op,'save') as save,patch.object(op,'cmd') as command:
            with self.assertRaises(c.Hold):op.start_own('md',self.t)
            save.assert_not_called();command.assert_not_called()
    def test_pending_job_is_not_terminal_and_foreign_cgroup_refused(self):
        self.assertFalse(c.terminal('md',dict(Job='42',ActiveState='inactive',MainPID='0',ControlPID='0')))
        with self.assertRaises(c.Hold):c.populated('md',dict(ControlGroup='/system.slice/legacy.service'))
    def test_false_approval_and_install_only_cannot_start(self):
        a=dict(run_id=c.RUN,manifest_sha256='pin',execution_review_accepted=True,operator_installation_authorized=True,operator_execution_authorized=False)
        with patch('verify_package.verify_directory',return_value=dict(manifest_sha256='pin')),patch.object(c.os,'geteuid',return_value=0),\
             patch.object(c,'protected'),patch.object(c,'trusted',side_effect=lambda p:c.enc(a)):
            self.assertEqual(c.authority(False),'pin')
            with self.assertRaises(c.Hold):c.authority(True)
            a['operator_installation_authorized']=False
            with self.assertRaises(c.Hold):c.authority(False)
    def test_ready_auth_expiry_readonly_binding_not_extended_to_soak_end(self):
        r=dict(schema='finam.md.ready-receipt.v1',run_id=c.RUN,boot_id=self.t['boot_id'],completed_at_ms=self.t['created_at_ms'],
            readonly=True,selected_account_sha256=self.c['selected_account_sha256'],binding_sha256=self.c['binding_sha256'],
            auth_expires_at_ms=self.t['created_at_ms']+900000,inputs_validated=True,protected_equal=True,clock_uncertainty_ms=10)
        readiness.validate_ready(self.c,r,self.t,self.t['start_ms'])
        self.assertLess(r['auth_expires_at_ms'],self.t['hard_deadline_ms'])
        for edit in [dict(readonly=False),dict(selected_account_sha256='foreign'),dict(auth_expires_at_ms=self.t['start_ms']+120000)]:
            with self.subTest(edit=edit),self.assertRaises(c.Hold):readiness.validate_ready(self.c,dict(r,**edit),self.t,self.t['start_ms'])
    def test_fresh_phases_before_freeze_guards_before_prepare_and_no_start(self):
        clock=[self.t['created_at_ms']-600000];events=[]
        ready=dict(schema='finam.md.ready-receipt.v1',run_id=c.RUN,boot_id=self.t['boot_id'],completed_at_ms=self.t['created_at_ms'],
            readonly=True,selected_account_sha256=self.c['selected_account_sha256'],binding_sha256=self.c['binding_sha256'],
            auth_expires_at_ms=self.t['created_at_ms']+900000,inputs_validated=True,protected_equal=True,clock_uncertainty_ms=10)
        def prepare(config):events.append('ready');clock[0]=self.t['created_at_ms'];return ready,schedule(self.c,self.t)
        def freeze(config,at):events.append('freeze');return c.timing(config,at)
        def command(*args,**kw):
            if args[:2]==('systemctl','enable'):events.append(args[-1])
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            with patch.object(op,'B',root),patch.object(op,'INSTALL',root),patch.object(op,'DATA',root),patch.object(op,'TMP',root/'absent'),\
                 patch.object(op,'require_official_calendar'),patch.object(op,'authority',return_value='pin'),patch.object(op,'contract',return_value=self.c),patch.object(op,'load',return_value=dict(manifest_sha256='pin')),\
                 patch.object(op,'save'),patch.object(op,'state',return_value=dict(ExecMainPID='0')),patch.object(op,'terminal',return_value=True),\
                 patch.object(op,'prepare_inputs',side_effect=prepare),patch.object(op,'timing',side_effect=freeze),patch.object(op,'now',side_effect=lambda:clock[0]),\
                 patch.object(op,'cmd',side_effect=command),patch.object(op,'verify_guards',return_value={}),patch.object(readiness,'check_local_ready'),\
                 patch.object(op,'start_own') as start:
                op.arm();start.assert_not_called()
        self.assertLess(events.index('ready'),events.index('freeze'))
        self.assertEqual([v for v in events if v.endswith('.timer')],[c.unit(role)[:-8]+'.timer' for role in ['stop','emergency','finish','prepare']])
    def test_consumed_arm_attempt_never_reaches_provider_or_timers(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            with patch.object(op,'B',root),patch.object(op,'INSTALL',root),patch.object(op,'DATA',root),patch.object(op,'TMP',root/'absent'),\
                 patch.object(op,'require_official_calendar'),patch.object(op,'authority',return_value='pin'),patch.object(op,'contract',return_value=self.c),patch.object(op,'load',return_value=dict(manifest_sha256='pin')),\
                 patch.object(op,'now',return_value=self.t['created_at_ms']),patch.object(op,'save',side_effect=FileExistsError),\
                 patch.object(op,'prepare_inputs') as provider,patch.object(op,'cmd') as command:
                with self.assertRaises(FileExistsError):op.arm()
                provider.assert_not_called();command.assert_not_called()

class Recovery(unittest.TestCase):
    def rows(self,events):
        return [dict(sequence=n+1,event=e,connection_generation=1 if e=='TRANSPORT_LOST' else 2,at_ms=2000+n*100,timeframe_seconds=60,
            details=dict(last_open_ms=0,confirmed_at_ms=2000+n*100)) for n,e in enumerate(events)]
    def ws(self,g=2):return [dict(open_ms=0,source='ws_observed',connection_generation=g,received_at_ms=2050,finalized_at_ms=2100)]
    def chain(self):return ['TRANSPORT_LOST','WS_CONNECTING','BARS_SUBSCRIPTION_BOUND','RESYNC_COMPLETED','READY','BAR_PUBLISHED']
    def test_no_loss_not_exercised(self):self.assertEqual(recovery.stages([],[])['reconnect'],'NOT_EXERCISED')
    def test_complete_ordered_lineage_required(self):
        self.assertTrue(recovery.stages(self.rows(self.chain()),self.ws())['reconnect_observed'])
        for missing in ['WS_CONNECTING','BARS_SUBSCRIPTION_BOUND','RESYNC_COMPLETED','READY','BAR_PUBLISHED']:
            events=[e for e in self.chain() if e!=missing]
            with self.subTest(missing=missing):self.assertFalse(recovery.stages(self.rows(events),self.ws())['reconnect_observed'])
    def test_wrong_generation_and_progress_before_ready_not_recovered(self):
        self.assertFalse(recovery.stages(self.rows(self.chain()),self.ws(1))['reconnect_observed'])
        events=self.chain();events[-2:]=list(reversed(events[-2:]));self.assertFalse(recovery.stages(self.rows(events),self.ws())['reconnect_observed'])

if __name__=='__main__':unittest.main()
