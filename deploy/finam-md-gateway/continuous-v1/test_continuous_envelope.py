import importlib.util
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent
def module(name):
    s = importlib.util.spec_from_file_location(name, HERE/(name+'.py'))
    m = importlib.util.module_from_spec(s); s.loader.exec_module(m); return m
C = module('consumer_contract_fixtures')
W = module('exit_witness')

class Envelope(unittest.TestCase):
    def test_no_autorestart_or_destructive_prestart(self):
        md = (HERE/'finam-md-continuous-v1.service').read_text()
        rd = (HERE/'finam-md-continuous-redis-v1.service').read_text()
        for text in (md, rd):
            self.assertIn('Restart=no', text)
            self.assertNotIn('ExecStartPre=', text)
            self.assertNotIn('BindsTo=', text)
            self.assertNotIn('PartOf=', text)
        self.assertIn('KillMode=control-group', md)
        self.assertIn('TimeoutStopSec=15s', md)
        self.assertNotIn('RuntimeMaxSec=', md)
    def test_logging_isolated_and_bounded_not_exact_hard_cap(self):
        text = (HERE/'journald@finam-md-continuous-v1.conf').read_text()
        for field in ('SystemMaxUse=256M', 'SystemMaxFileSize=16M', 'MaxRetentionSec=7day'):
            self.assertIn(field, text)
        self.assertIn('LogNamespace=finam-md-continuous-v1', (HERE/'finam-md-continuous-v1.service').read_text())
    def test_stop_axes_never_infer_success_from_containment(self):
        r = W.assess({'SERVICE_RESULT':'exit-code','EXIT_CODE':'exited','EXIT_STATUS':'1'}, {}, 'populated 0\n')
        self.assertTrue(r['physical_containment']); self.assertFalse(r['main_success'])
        self.assertFalse(r['main_forced_kill_observed']); self.assertFalse(r['hard_deadline_proven'])
        r = W.assess({'SERVICE_RESULT':'timeout','EXIT_CODE':'killed','EXIT_STATUS':'KILL'}, {}, None)
        self.assertIsNone(r['physical_containment']); self.assertTrue(r['main_forced_kill_observed'])
    def test_profiles_previous_actual_session_not_yesterday(self):
        sessions = [{'date':d, 'production_allowed':ok, 'actually_traded':traded} for d,ok,traded in
            [('2026-11-27',True,True),('2026-11-28',False,False),('2026-11-29',False,False)]]
        for profile in ('weekday-only','DSVD-aware'):
            self.assertEqual(C.previous_session('2026-11-30', sessions, profile), '2026-11-27')
        # Hypothetical allowed Sunday in a different week, not cancelled 29 Nov.
        sessions = [{'date':'2026-12-04','production_allowed':True,'actually_traded':True},
                    {'date':'2026-12-06','production_allowed':True,'actually_traded':True}]
        self.assertEqual(C.previous_session('2026-12-07', sessions, 'weekday-only'),'2026-12-04')
        self.assertEqual(C.previous_session('2026-12-07', sessions, 'DSVD-aware'),'2026-12-06')
    def test_receipt_delivery_boundary_and_context(self):
        fields = dict(close_ms=10000,checked_ms=10001,post_readback_receipt_ms=11000,delivered_ms=12000,
            receipt_durable=True,observed_live=True,checkpoint_gap=False,context_retained=True)
        self.assertEqual(C.admission(**fields),'TIMELY_LIVE')
        for edit in ({'delivered_ms':12001},{'post_readback_receipt_ms':12001,'delivered_ms':12002}, {'observed_live':False}):
            self.assertEqual(C.admission(**dict(fields,**edit)), 'LATE_RECOVERY_CONTEXT_ONLY')
        self.assertEqual(C.admission(**dict(fields,receipt_durable=False)),'RECEIPT_MISSING_NOT_LIVE')
        for edit in ({'checkpoint_gap':True},{'context_retained':False}):
            self.assertEqual(C.admission(**dict(fields,**edit)),'CONTEXT_HOLD_RESEED_OR_VERIFIED_ARCHIVE')
    def test_independent_checkpoint_contract(self):
        # Contract data fixture, deliberately not a running consumer.
        checkpoints = {'A': {'profile':'weekday-only','stream_id':'100-0','state_sha':'a'*64},
                       'B': {'profile':'DSVD-aware','stream_id':'200-0','state_sha':'b'*64}}
        before = dict(checkpoints['B']); checkpoints['A']['stream_id']='300-0'
        self.assertEqual(checkpoints['B'],before)

if __name__ == '__main__':
    unittest.main()
