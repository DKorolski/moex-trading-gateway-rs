import json
import unittest
from finam_md_observation_bounds import describe

class Boundaries(unittest.TestCase):
    def frame(self,times):
        rows=[]
        for n,t in enumerate(times):
            e=dict(schema='finam.md.lifecycle.v1',instrument='imoexf',sequence=n+1,event='HEARTBEAT',at_ms=t)
            rows.append(json.dumps(dict(__CURSOR=str(n),__REALTIME_TIMESTAMP=str(t*1000+100),MESSAGE=json.dumps(e))))
        return dict(stage='JOURNAL_SLICE',data=dict(namespace='md',chunk=dict(command=dict(stdout='\n'.join(rows)))))
    def test_overflow_retained_and_cursor_not_rewound(self):
        r=describe([self.frame([900,1000,1001,1020])],1000,{'md':'3'})
        self.assertEqual(r['actual_last_collected_event_ms'],1020);self.assertEqual(r['collected_events'],4)
        self.assertEqual(r['events_at_or_before_requested_cutoff'],2);self.assertEqual(len(r['events_after_requested_cutoff']),2)
        self.assertEqual(r['next_cursors'],{'md':'3'});self.assertFalse(r['raw_evidence_changed'])
    def test_event_time_not_journal_realtime(self):
        r=describe([self.frame([1000])],1000,{'md':'0'})
        self.assertEqual(r['events_after_requested_cutoff'],[])
        self.assertEqual(len(r['journal_records_after_requested_cutoff']),1)
    def test_cursor_rollback_is_rejected(self):
        with self.assertRaises(ValueError):describe([self.frame([1000,1001])],1000,{'md':'0'})
    def test_empty_slice_preserves_prior_cursor_without_fabricating_time(self):
        r=describe([],1000,{'md':'old'});self.assertIsNone(r['actual_last_collected_event_ms']);self.assertEqual(r['next_cursors'],{'md':'old'})
if __name__=='__main__':unittest.main()
