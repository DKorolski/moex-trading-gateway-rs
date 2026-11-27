"""Offline procedure negatives; no host service/provider operations."""
import ast, json, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
import analysis, common as c
import importlib.util
spec=importlib.util.spec_from_file_location('md_execution_operator',Path(__file__).with_name('md_operator.py'))
op=importlib.util.module_from_spec(spec);spec.loader.exec_module(op)
import units
import exit_witness
import test_exit_support

class Procedure(unittest.TestCase):
    def setUp(self):self.contract=c.load(Path(__file__).with_name('contract.json'))
    def test_exact_closed_contract(self):
        self.assertEqual(c.contract(),self.contract)
        self.assertTrue(all(not self.contract[k] for k in ['orders','models','db0','retry','rollover','adopt_previous']))
    def test_ready_arming_without_old_future_session_wait(self):
        t=c.timing(self.contract,c.ms('2026-11-27T15:00:00Z'))
        self.assertEqual(t['start_ms'],c.ms('2026-11-27T15:02:00Z'))
    def test_roundup_is_two_to_three_minutes_after_readiness(self):
        at=c.ms('2026-11-27T16:02:17Z');t=c.timing(self.contract,at)
        self.assertEqual(t['start_ms'],c.ms('2026-11-27T16:05:00Z'))
        self.assertGreaterEqual(t['start_ms']-at,120000);self.assertLess(t['start_ms']-at,180000)
    def test_latest_arming(self):
        t=c.timing(self.contract,c.ms('2026-11-27T19:58:00Z'));self.assertEqual(t['start_ms'],c.ms('2026-11-27T20:00:00Z'))
    def test_late_arming_no_rollover(self):
        with self.assertRaises(c.Hold):c.timing(self.contract,c.ms('2026-11-27T19:58:00.001Z'))
    def test_next_day_no_rollover(self):
        with self.assertRaises(c.Hold):c.timing(self.contract,c.ms('2026-11-28T04:00:00Z'))
    def test_stop_order_absolute_margin(self):
        t=c.timing(self.contract,c.ms('2026-11-27T15:30:00Z'))
        self.assertEqual(t['hard_deadline_ms']-t['start_ms'],2700000)
        self.assertTrue(t['prepare_ms']<t['start_ms']<t['start_before_ms']<t['normal_stop_ms']<t['emergency_ms']<t['hard_deadline_ms'])
        self.assertEqual(t['hard_deadline_ms']-t['normal_stop_ms'],30000)
    def test_exact_timer_profile(self):
        for n,b in units.controllers(c.timing(self.contract,c.ms('2026-11-27T15:30:00Z'))).items():
            if n.endswith('.timer'):
                self.assertIn(' UTC\n',b);self.assertIn('AccuracySec=1us',b);self.assertIn('RandomizedDelaySec=0',b)
                self.assertIn('Persistent=false',b);self.assertNotIn('OnUnitActiveSec',b);self.assertNotIn('OnBootSec',b)
    def test_unit_scope_rejects_legacy(self):
        with self.assertRaises(c.Hold):c.unit('moex-finam-paper-ws')
    def test_service_no_restart_privileges_or_model(self):
        for b in units.services().values():
            self.assertIn('Restart=no',b);self.assertIn('CapabilityBoundingSet=\n',b)
            self.assertIn('NoNewPrivileges=yes',b);self.assertNotIn('finam-signal-shadow',b)
    def test_duplicate_json_nested(self):
        for b in [b'{"a":1,"a":2}',b'{"a":{"b":1,"b":2}}']:
            with self.assertRaises(c.Hold):c.decode(b)
    def test_nonfinite_json(self):
        for b in [b'{"x":NaN}',b'{"x":Infinity}']:
            with self.assertRaises(c.Hold):c.decode(b)
    def test_false_approval_cannot_authorize(self):
        a=c.load(Path(__file__).with_name('authorization.example.json'))
        with patch('verify_package.verify_directory',return_value={'manifest_sha256':'pin'}),patch.object(c.os,'geteuid',return_value=0),patch.object(c,'protected'),patch.object(c,'trusted',return_value=c.enc(a)):
            with self.assertRaises(c.Hold):c.authority(True)
    def test_install_approval_without_run_approval(self):
        a=dict(run_id=c.RUN,manifest_sha256='pin',execution_review_accepted=True,operator_installation_authorized=True,operator_execution_authorized=False)
        with patch('verify_package.verify_directory',return_value={'manifest_sha256':'pin'}),patch.object(c.os,'geteuid',return_value=0),patch.object(c,'protected'),patch.object(c,'trusted',return_value=c.enc(a)):
            self.assertEqual(c.authority(False),'pin')
            with self.assertRaises(c.Hold):c.authority(True)
    def test_subtree_population_not_leaf_pid(self):
        with tempfile.TemporaryDirectory() as d:
            base=Path(d);p=base/'system.slice'/c.unit('md');p.mkdir(parents=True);(p/'cgroup.events').write_text('populated 1\nfrozen 0\n')
            s=dict(MainPID='0',ControlPID='0',ControlGroup='/system.slice/'+c.unit('md'),Job='0',ActiveState='inactive')
            with patch.object(c,'Path',return_value=base):self.assertFalse(c.terminal('md',s))
            (p/'cgroup.events').write_text('populated 0\nfrozen 0\n')
            with patch.object(c,'Path',return_value=base):self.assertTrue(c.terminal('md',s))
    def test_foreign_cgroup_rejected(self):
        with self.assertRaises(c.Hold):c.populated('md',dict(ControlGroup='/system.slice/moex-finam-paper-ws.service'))
    def test_unknown_owner_never_signalled(self):
        import containment,time
        from types import SimpleNamespace
        with patch.object(op,'verify_own',side_effect=c.Hold('REPLACED_INVOCATION')),patch.object(op,'revoke'),patch.object(op,'cmd') as command:
            out=containment.one_role(SimpleNamespace(**vars(op)),'md',True,time.monotonic()+1,Path('/unused'))
            self.assertFalse(out['contained']);self.assertEqual(out['reason'],'REPLACED_INVOCATION')
            command.assert_not_called()
    def test_missing_stop_policy_never_signalled(self):
        with patch.object(op,'load',side_effect=FileNotFoundError),patch.object(op,'cmd') as command:
            with self.assertRaises(FileNotFoundError):op.stop_owned(True)
            command.assert_not_called()
    def test_auth_module_closed_routes_no_live_import(self):
        source=Path(__file__).with_name('auth_calendar.py').read_text();tree=ast.parse(source)
        ns={};body=[n for n in tree.body if isinstance(n,(ast.Import,ast.ImportFrom,ast.FunctionDef,ast.ClassDef))]
        exec(compile(ast.Module(body=body,type_ignores=[]),'auth_library_only','exec'),ns)
        with self.assertRaises(ValueError):ns['parse']('{"readonly":false,"readonly":true}')
        self.assertIn("'/v1/sessions','/v1/sessions/details'",source)
        self.assertNotIn('/orders',source);self.assertNotIn('wss://',source)
        self.assertIn('UNAVAILABLE_M10_NOT_ADMITTED',source)
    def test_valid_log_counter_and_missing_counter(self):
        row=dict(schema='finam.md.lifecycle.v1',run_id=c.RUN,instrument='imoexf',pid=100,sequence=1,
            event='START',at_ms=100,details={},models_attached=False,orders=False)
        self.assertEqual(len(analysis.parse_logs(c.enc(row))),1)
        row['sequence']=2
        with self.assertRaises(c.Hold):analysis.parse_logs(c.enc(row))
    def test_concurrent_log_emit_permutation_not_rewritten(self):
        row=dict(schema='finam.md.lifecycle.v1',run_id=c.RUN,instrument='imoexf',pid=100,
            event='START',at_ms=100,details={},models_attached=False,orders=False)
        raw=b'\n'.join(c.enc(dict(row,sequence=n)) for n in [2,1])
        self.assertEqual([r['sequence'] for r in analysis.parse_logs(raw)],[2,1])
    def test_duplicate_log_counter_refused(self):
        row=dict(schema='finam.md.lifecycle.v1',run_id=c.RUN,instrument='imoexf',pid=100,sequence=1,
            event='START',at_ms=100,details={},models_attached=False,orders=False)
        with self.assertRaises(c.Hold):analysis.parse_logs(c.enc(row)+b'\n'+c.enc(row))
    def test_exec_start_pre_config_receipt_is_not_live_event(self):
        row=dict(status='CONFIG_VALID_NOT_ADMITTED',instruments=['imoexf','usdrubf','riz6'],run_for_seconds=2700,
            timeframe_seconds=60,m10_enabled=True,models_attached=False,orders=False)
        self.assertEqual(analysis.parse_logs(c.enc(row)),[])
    def test_wrong_config_receipt_cannot_be_ignored(self):
        row=dict(status='CONFIG_VALID_NOT_ADMITTED',instruments=['imoexf','usdrubf','riz6'],run_for_seconds=2700,
            timeframe_seconds=60,m10_enabled=True,models_attached=True,orders=False)
        with self.assertRaises(c.Hold):analysis.parse_logs(c.enc(row))
    def test_timer_preview_has_no_activation_authority(self):
        self.assertFalse(self.contract['activation_authorized']);self.assertFalse(self.contract['installation_authorized'])
    def fixture_result(self,changed_state=None,closed=True,m10_hold=False,quiet=False,extra=None):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);at=c.ms('2026-11-27T15:30:00Z');t=c.timing(self.contract,at);records=[];streams={}
            observed=t['start_ms']+1000
            names=['START','AUTH_READY','HANDSHAKE','SUBSCRIBE_SENT','BARS_SUBSCRIPTION_BOUND','BARS_RECEIVED','READY','AUTH_READY','STOPPED']
            for instrument in ['imoexf','usdrubf','riz6']:
                gen=0
                for n,event in enumerate(names,1):
                    details={}
                    if event=='AUTH_READY':gen+=1;details['auth_generation']=gen
                    records.append(dict(schema='finam.md.lifecycle.v1',run_id=c.RUN,instrument=instrument,pid=100,
                        sequence=n,event=event,at_ms=observed+n,details=details,models_attached=False,orders=False,timeframe_seconds=60))
                if m10_hold:
                    records.append(dict(records[-1],sequence=len(names)+1,event='SOURCE_HOLD',timeframe_seconds=600))
                key='finam_md_v1:'+c.RUN+':'+instrument
                streams[key+':m1']=[] if quiet else [['1-0',dict(payload=json.dumps(dict(source='ws_observed',open_ms=observed+60000,
                    close_ms=observed+120000,received_at_ms=observed+61000,finalized_at_ms=observed+121000)))]]
                streams[key+':m10']=[['1-0',dict(payload=json.dumps(dict(open_ms=t['start_ms']+600000,close_ms=t['start_ms']+1200000,
                    checked_at_ms=t['start_ms']+1201000,proof=dict(kind='ws'),bar={})))]]
            (root/'gateway.jsonl').write_bytes(b'\n'.join(c.enc(v) for v in records))
            (root/'redis-after-md-stop.json').write_bytes(c.enc(dict(streams=streams)))
            deadline=(t['hard_deadline_ms']-t['wall_mono_offset_ms'])*1000
            states={r:dict(ExecMainPID='100',ExecMainExitTimestampMonotonic=str(deadline-10000),Result='success',ExecMainCode='1',ExecMainStatus='0',
                InvocationID=('1' if r=='md' else '2')*32) for r in ['md','redis']}
            if changed_state:states['md'].update(changed_state(deadline))
            roles={}
            for role,s in list(states.items()):
                raw,owner,facts,digest=test_exit_support.write(root,role,t,s);states[role]=raw
                witness=dict(run_id=c.RUN,boot_id=t['boot_id'],role=role,invocation_id=s['InvocationID'],owner=owner,
                    unit_sha256='pin-'+role,observed_mono_us=deadline-5000,subtree_empty=True,pending_job=0,main_pid=0,control_pid=0,
                    state=raw,exit_facts=facts,exit_witness_sha256=digest)
                roles[role]=dict(contained=True,forced=False,logging_complete=True,witness=witness)
            for name in ['stop.json','emergency.json']:(root/name).write_bytes(c.enc(dict(roles=roles,forced=False,logging_complete=True)))
            if extra:extra(root,t,states)
            capture=t['hard_deadline_ms']+5000
            # Fixture files are local-user owned; production still uses trusted root0600.
            with patch.object(exit_witness,'trusted',side_effect=lambda p:Path(p).read_bytes()),\
                 patch.object(analysis,'now',return_value=capture),patch.object(analysis.time,'monotonic_ns',return_value=(capture-t['wall_mono_offset_ms'])*1000000):
                return analysis.summarize(root,t,states,closed,True)
    def test_result_never_grants_model_or_live(self):
        r=self.fixture_result();self.assertEqual(r['status'],'BOUNDED_MD_SMOKE_OBSERVED')
        self.assertFalse(r['model_readiness']);self.assertFalse(r['orders']);self.assertFalse(r['full_day_credit'])
    def test_late_exit_is_not_bounded_success(self):
        r=self.fixture_result(lambda d:dict(ExecMainExitTimestampMonotonic=str(d+1)))
        self.assertIn('MD_EXIT_DEADLINE_NOT_PROVEN',r['issues']);self.assertFalse(r['hard_deadline_proven'])
    def test_forced_exit_cannot_pass(self):
        r=self.fixture_result(lambda _:dict(ExecMainCode='2',ExecMainStatus='9',Result='signal'))
        self.assertIn('MD_NONZERO_OR_FORCED_EXIT',r['issues'])
    def test_populated_subtree_cannot_pass(self):
        r=self.fixture_result(closed=False);self.assertIn('HARD_DEADLINE_SUBTREE_NOT_EMPTY',r['issues'])
    def test_m10_hold_keeps_m1_observation_separate(self):
        r=self.fixture_result(m10_hold=True)
        self.assertEqual(r['status'],'HOLD_OR_PARTIAL')
        self.assertTrue(all(v['m1_observed_qualification'] for v in r['instruments'].values()))
    def test_quiet_market_not_fabricated_as_fresh_m1(self):
        r=self.fixture_result(quiet=True);self.assertTrue(all(v['m1_ws_observed']==0 for v in r['instruments'].values()))
        self.assertEqual(r['status'],'HOLD_OR_PARTIAL')
    def test_all_python_syntax(self):
        for p in Path(__file__).parent.glob('*.py'):compile(p.read_text(),str(p),'exec')

if __name__=='__main__':unittest.main()
