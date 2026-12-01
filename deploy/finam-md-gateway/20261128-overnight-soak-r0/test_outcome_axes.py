"""Pure additive reporting checks. No native or safety qualification credit."""
import unittest
from analysis import outcome_axes

class OutcomeAxes(unittest.TestCase):
    def test_nonzero_is_distinct_from_force_and_physical_containment(self):
        states={role:dict(provenance='root_exec_stop_post',Result='exit-code' if role=='md' else 'success',
            ExecMainCode='1',ExecMainStatus='1' if role=='md' else '0',ExecMainExitTimestampMonotonic='99')
            for role in ('md','redis')}
        result=outcome_axes(True,True,dict(md=True,redis=True),states,100,[])
        self.assertTrue(result['physical_containment_proven'])
        self.assertEqual(result['main_exit_outcomes'],dict(md='FAILED',redis='SUCCESS'))
        self.assertEqual(result['forced_action_evidence'],'NOT_RECORDED')
        forced=outcome_axes(True,True,dict(md=False,redis=True),states,100,['FORCED_INTENT_NO_CREDIT'])
        self.assertFalse(forced['physical_containment_proven'])
        self.assertEqual(forced['forced_action_evidence'],'RECORDED_FORCE_OR_UNCERTAINTY')
        unknown=outcome_axes(False,True,dict(md=False),dict(md=dict(ExecMainExitTimestampMonotonic='0')),100,['stop.json_RECEIPT_MISSING'])
        self.assertEqual(unknown['main_exit_outcomes']['md'],'UNPROVEN')
        self.assertEqual(unknown['forced_action_evidence'],'UNKNOWN')
        self.assertFalse(unknown['physical_containment_proven'])

if __name__=='__main__':unittest.main()
