"""P2 diagnostic-only regressions; no provider, manager or native/fsync credit."""
import copy,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
import analysis,common as c,exit_witness as ew,recovery_observation as recovery
import test_soak
from test_exit_support import write
from test_support import export_fixture

class SnapshotDiagnostic(unittest.TestCase):
    def setUp(self):self.fixture=test_soak.Inventory();self.fixture.setUp()
    def assert_unknown(self,result):
        self.assertFalse(result['export_complete']);self.assertIn('SNAPSHOT_UNAVAILABLE',result['issues'])
        self.assertNotIn('UnboundLocalError',str(result))
        for lane in result['lanes'].values():
            self.assertEqual(lane['status'],'PARTIAL');self.assertEqual(lane['issues'],['SNAPSHOT_UNAVAILABLE'])
            for key in ['terminal_rest_eod','next_open_ws_m1','next_open_m10','eod_days','plan_days','next_day_accounting',
                        'post_open_observation','phase_inventory','m10_source_mix','revisions_vs_retained_m1','resource_info']:
                self.assertIsNone(lane[key],key)
    def test_missing_snapshot_does_not_use_supplied_cached_inventory(self):
        self.assert_unknown(self.fixture.evaluate(evidence_edit=lambda root:(root/'redis-after-md-stop.json').unlink()))
    def test_corrupt_json_is_unknown_not_a_decode_or_unbound_failure(self):
        self.assert_unknown(self.fixture.evaluate(evidence_edit=lambda root:(root/'redis-after-md-stop.json').write_bytes(b'{bad')))
    def test_bad_envelope_is_unknown(self):
        for value in [[],None,dict(streams=[]),dict(streams={},captured_at_ms='not-an-int')]:
            with self.subTest(value=value):
                self.assert_unknown(self.fixture.evaluate(evidence_edit=lambda root:(root/'redis-after-md-stop.json').write_bytes(c.enc(value))))
    def test_readable_unsealed_snapshot_preserves_existing_inventory_diagnostics(self):
        result=self.fixture.evaluate(sealed=False)
        self.assertFalse(result['export_complete']);self.assertNotIn('SNAPSHOT_UNAVAILABLE',result['issues'])
        for lane in result['lanes'].values():self.assertTrue(lane['terminal_rest_eod']);self.assertGreater(lane['next_open_ws_m1'],0)
    def test_recovery_logs_preserved_without_inventing_readback_or_failed_attempt(self):
        events=['TRANSPORT_LOST','WS_CONNECTING','BARS_SUBSCRIPTION_BOUND','RESYNC_COMPLETED','READY','BAR_PUBLISHED']
        rows=[dict(sequence=n+1,event=name,connection_generation=1 if n==0 else 2,at_ms=1000+n,
            timeframe_seconds=60,details={}) for n,name in enumerate(events)]
        result=recovery.unavailable_inventory_stages(rows)
        for key in ['transport_loss','reconnect_attempt','subscription_rebound','resync_after_loss','ready_after_loss']:
            self.assertEqual(result[key],'OBSERVED')
        self.assertEqual(result['reconnect'],'UNPROVEN_SNAPSHOT_UNAVAILABLE')
        for key in ['reconnect_observed','recovered_cycles','failed_attempts']:self.assertIsNone(result[key])
        self.assertTrue(result['recovery_cycles'][0]['attempts'][0]['ready'])
        self.assertIsNone(result['recovery_cycles'][0]['attempts'][0]['canonical_progress'])
        self.assertEqual(recovery.unavailable_inventory_stages([])['reconnect'],'NOT_EXERCISED')
    def summary(self,body):
        t=self.fixture.t;offset=t['wall_mono_offset_ms'];end=t['normal_stop_ms']
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);states={};facts={}
            for role,pid in [('md','123'),('redis','456')]:
                state=dict(ExecMainPID=pid,ExecMainExitTimestampMonotonic=str((end-offset)*1000),Result='success',
                    ExecMainCode='1',ExecMainStatus='0',InvocationID=('1' if role=='md' else '2')*32)
                raw,_,facts[role],_=write(root,role,t,state);states[role]=raw
            logs=[]
            for lane in ['imoexf','usdrubf','riz6']:
                logs.append(dict(schema='finam.md.lifecycle.v1',run_id=c.RUN,instrument=lane,models_attached=False,orders=False,
                    sequence=1,pid=123,at_ms=t['start_ms']+2000,event='AUTH_READY',connection_generation=1,
                    details=dict(auth_generation=1,expires_at_ms=end+200000)))
            (root/'gateway.jsonl').write_bytes(b'\n'.join(c.enc(v) for v in logs))
            (root/'trading-window.json').write_bytes(c.enc(dict(schema='finam.md.overnight-phase-plan.v1',run_id=c.RUN,
                timing=t,unknown_gaps_admitted=False,lanes={lane:dict(phases=[]) for lane in ['imoexf','usdrubf','riz6']})))
            if body is not None:(root/'redis-after-md-stop.json').write_bytes(body)
            # Ownership and safety flags mocked for this pure reporting test;
            # native receipts/independent no-job proofs are reviewed separately.
            with patch.object(ew,'trusted',side_effect=lambda path:Path(path).read_bytes()),\
                 patch.object(analysis,'safety_evidence',return_value=([],dict(md=True,redis=True))),\
                 patch.object(analysis,'now',side_effect=lambda:analysis.time.monotonic_ns()//1000000+offset):
                result=analysis.summarize(root,t,states,True,True)
            self.assertEqual(result['status'],'HOLD_OR_PARTIAL');self.assertTrue(result['hard_deadline_proven'])
            self.assertEqual(result['exit_facts'],facts);self.assertIn('SNAPSHOT_UNAVAILABLE',result['issues'])
            self.assertFalse(result['export_complete']);self.assertFalse(result['model_readiness'])
            self.assertNotIn('UnboundLocalError',str(result))
            for lane in result['instruments'].values():
                self.assertEqual(lane['events'],dict(AUTH_READY=1));self.assertEqual(lane['auth_generations'],[1])
                for key in ['m1_ws_retained','m1_ws_observed','m1_ws_boundary_or_context','m1_rest_context','m10_slots',
                            'm10_empty_slots','m10_ws_after_start','m10_timely_rest','m10_timely_empty','m10_before_start_context']:
                    self.assertIsNone(lane[key],key)
                self.assertFalse(lane['m1_observed_qualification'])
    def test_missing_summary_preserves_lifecycle_and_exit_facts(self):self.summary(None)
    def test_corrupt_summary_returns_conservative_result(self):
        for body in [b'{bad',b'[]',b'{"streams":[],"captured_at_ms":1}']:
            with self.subTest(body=body):self.summary(body)

if __name__=='__main__':unittest.main()
