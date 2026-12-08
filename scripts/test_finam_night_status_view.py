import unittest
from finam_night_status_view import view
class ObservationTests(unittest.TestCase):
    def test_caught_up_empty_source_is_not_market_readiness(self):
        for phase in ('WAIT_UPSTREAM','WAIT_SESSION','HOLD'):
            v=view(dict(at_ms=1000,process_alive=True,status_fresh=True,lines={'imoexf:60':dict(phase=phase,market_ready=False)}),dict(polled_at_ms=1000,readiness='REFERENCE_CAUGHT_UP_TO_RETAINED',model_slots=0,generation=1),True,1000)
            self.assertEqual(v['summary'],'REFERENCE_CAUGHT_UP_SOURCE_NOT_READY');self.assertFalse(v['source_market_ready']);self.assertEqual(v['consumer_retained_cursor'],0)
    def test_dead_or_stale_md_cannot_be_promoted_by_a_cached_line(self):
        for alive,fresh in [(False,True),(True,False),(None,True)]:
            v=view(dict(at_ms=1000,process_alive=alive,status_fresh=fresh,lines={'imoexf:60':dict(market_ready=True)}),{},True,1000)
            self.assertFalse(v['source_market_ready'])
    def test_unknown_consumer_identity_is_explicit(self):
        v=view({},dict(readiness='REFERENCE_CAUGHT_UP_TO_RETAINED'),None,1000)
        self.assertIsNone(v['consumer_process_alive']);self.assertFalse(v['live_credit']);self.assertFalse(v['orders'])
    def test_old_cut_cannot_be_presented_as_current_model_or_market(self):
        v=view(dict(at_ms=1000,process_alive=True,status_fresh=True,lines={'imoexf:60':dict(market_ready=True)}),dict(readiness='REFERENCE_CAUGHT_UP_TO_RETAINED',polled_at_ms=1000),True,20000)
        self.assertFalse(v['source_market_ready']);self.assertFalse(v['reference_caught_up_to_retained']);self.assertTrue(v['reference_last_reported_caught_up'])
    def test_independent_current_observations_can_be_ready_without_live_credit(self):
        v=view(dict(at_ms=1000,process_alive=True,status_fresh=True,lines={'imoexf:60':dict(market_ready=True),'imoexf:600':dict(accounting_status='CURRENT',canonical_accounting_current=True)}),dict(readiness='REFERENCE_CAUGHT_UP_TO_RETAINED',polled_at_ms=1000),True,1000)
        self.assertEqual(v['summary'],'SOURCE_READY_REFERENCE_CAUGHT_UP');self.assertFalse(v['live_credit'])
    def test_p2_m10_hold_due_missing_unknown_never_mint_aggregate_green(self):
        for state in ('HOLD','DUE','NOT_OBSERVED','UNKNOWN'):
            md=dict(at_ms=1000,process_alive=True,status_fresh=True,lines={'imoexf:60':dict(market_ready=True)})
            if state!='NOT_OBSERVED':md['lines']['imoexf:600']=dict(phase=state,accounting_status=state,canonical_accounting_current=state=='HOLD')
            v=view(md,dict(readiness='REFERENCE_CAUGHT_UP_TO_RETAINED',polled_at_ms=1000),True,1000)
            self.assertTrue(v['source_m1_market_ready']);self.assertFalse(v['source_m10_accounting_current']);self.assertFalse(v['source_market_ready']);self.assertTrue(v['reference_caught_up_to_retained'])
            self.assertEqual(v['source_m10_status'],state);self.assertEqual(v['summary'],'REFERENCE_CAUGHT_UP_SOURCE_NOT_READY')
    def test_p2_effective_m10_latch_wins_over_cached_current(self):
        for held in ('global','imoexf:600'):
            md=dict(at_ms=1000,process_alive=True,status_fresh=True,holds={held:{}},lines={'imoexf:60':dict(market_ready=True),'imoexf:600':dict(accounting_status='CURRENT',canonical_accounting_current=True)})
            v=view(md,{},False,1000);self.assertEqual(v['source_m10_status'],'HOLD');self.assertFalse(v['source_market_ready'])
if __name__=='__main__':unittest.main()
