import copy,io,json,tempfile,time,unittest
from pathlib import Path
from unittest.mock import patch
import common as c, readiness as r, units, redis_io, analysis, soak_analysis as sa
from test_support import profile,schedule,inventory

class Duration(unittest.TestCase):
    def setUp(self):self.c=profile();self.at=c.ms('2026-11-30T12:00:00Z')
    def test_template_cannot_be_used_for_install_or_arm(self):
        self.assertTrue(c.contract()['template_only'])
        with self.assertRaisesRegex(c.Hold,'EXACT_WINDOW_NOT_CONFIGURED'):c.timing(c.contract(),self.at)
    def test_nanosecond_evidence_parsed_without_rounding_or_rewriting(self):
        self.assertEqual(c.ms('2026-11-27T16:55:00.512306738Z'),c.ms('2026-11-27T19:55:00.512+03:00'))
        self.assertEqual(c.ms('2026-11-27T16:55:00.999999999Z')%1000,999)
        with self.assertRaises(c.Hold):c.ms('2026-11-27T16:55:00')
    def test_geometry_and_rollover_are_explicit(self):
        for duration in [7200,64800,86400]:
            config=dict(self.c,duration_seconds=duration,hard_deadline_offset_seconds=duration)
            t=c.timing(config,self.at+17000)
            self.assertEqual(t['start_ms'],self.at+180000)
            self.assertEqual(t['hard_deadline_ms']-t['start_ms'],duration*1000)
            self.assertEqual(t['hard_deadline_ms']-t['redis_stop_ms'],15000)
            self.assertEqual(t['hard_deadline_ms']-t['normal_stop_ms'],30000)
    def test_exact_window_last_millisecond_and_no_next_day_adoption(self):
        last=c.ms(self.c['start_corridor_end'])-120000
        c.timing(self.c,last)
        for at in [last+1,c.ms('2026-12-01T04:00:00Z')]:
            with self.assertRaises(c.Hold):c.timing(self.c,at)
    def test_all_duration_consumers_use_one_contract(self):
        with patch.object(units,'contract',return_value=self.c):
            rendered=units.services()
        self.assertIn('RuntimeMaxSec=64800s',rendered[c.unit('md')])
        self.assertIn('RuntimeMaxSec=65040s',rendered[c.unit('redis')])
        row=dict(status='CONFIG_VALID_NOT_ADMITTED',instruments=['imoexf','usdrubf','riz6'],run_for_seconds=64800,
            timeframe_seconds=60,m10_enabled=True,models_attached=False,orders=False)
        with patch.object(analysis,'contract',return_value=self.c):
            self.assertEqual(analysis.parse_logs(c.enc(row)),[])
            row['run_for_seconds']=2700
            with self.assertRaises(c.Hold):analysis.parse_logs(c.enc(row))
    def test_bad_duration_and_scope_contract_refused(self):
        for edit in [dict(duration_seconds=86401),dict(duration_seconds=True),dict(duration_seconds=0),
                     dict(hard_deadline_offset_seconds=1),dict(models=True),dict(redis_db=0),dict(readonly=False),
                     dict(snapshot_page_rows=100000),dict(snapshot_row_caps=dict(m1=999999))]:
            config=dict(self.c,**edit)
            with self.subTest(edit=edit),patch.object(c,'load',return_value=config),self.assertRaises(c.Hold):c.contract()
    def test_guards_exact_one_shot_no_privilege_expansion(self):
        t=c.timing(self.c,self.at)
        for name,text in units.controllers(t).items():
            if name.endswith('.timer'):
                self.assertIn(' UTC\n',text);self.assertIn('AccuracySec=1us',text);self.assertIn('Persistent=false',text)
        for text in units.services().values():
            self.assertIn('ExecStopPost=!/',text);self.assertIn('CapabilityBoundingSet=\n',text);self.assertIn('Restart=no',text)
            self.assertNotIn('SYS_ADMIN',text)

class Phases(unittest.TestCase):
    def setUp(self):self.c=profile();self.t=c.timing(self.c,c.ms('2026-11-30T12:00:00Z'));self.auth=schedule(self.c,self.t)
    def plan(self,auth=None):return r.phase_plan(self.auth if auth is None else auth,self.t,self.c)
    def alter(self,lane,mutate):
        auth=copy.deepcopy(self.auth);source=auth['sources'][lane];raw=c.decode(source['raw_body']);mutate(raw)
        source['raw_body']=c.enc(raw).decode();source['response_sha256']=c.sha(source['raw_body'].encode());source['declared_body_bytes']=len(source['raw_body'].encode());return auth
    def test_full_overnight_three_lanes_not_m10_admission(self):
        p=self.plan();self.assertEqual(len(p['lanes']),3)
        for lane in p['lanes'].values():
            self.assertEqual([x['kind'] for x in lane['phases']],['trading','quiet','auction','trading'])
            self.assertFalse(lane['canonical_plan_admitted'])
            self.assertLess(lane['terminal_m10_open_ms'],lane['next_trading_ms'])
    def test_missing_quiet_is_unknown_not_inferred_closed(self):
        auth=self.alter('riz6',lambda raw:raw['sessions'].pop(2))
        with self.assertRaisesRegex(c.Hold,'UNKNOWN_OR_CONFLICTING'):self.plan(auth)
    def test_unknown_kind_refused_even_if_outside_window(self):
        auth=self.alter('imoexf',lambda raw:raw['sessions'][0].update(type='HOLIDAY_GUESS'))
        with self.assertRaisesRegex(c.Hold,'UNKNOWN_SESSION'):self.plan(auth)
    def test_conflicting_positive_and_quiet_refused(self):
        auth=self.alter('usdrubf',lambda raw:raw['sessions'].append(dict(type='CLOSED',interval=raw['sessions'][0]['interval'])))
        with self.assertRaises(c.Hold):self.plan(auth)
    def test_duplicate_equal_rows_are_not_a_gap(self):
        auth=self.alter('riz6',lambda raw:raw['sessions'].append(copy.deepcopy(raw['sessions'][1])))
        self.assertEqual(len(self.plan(auth)['lanes']),3)
    def test_stale_wrong_symbol_incomplete_or_future_receipts_refused(self):
        for edit in [dict(received_at_ms=self.t['created_at_ms']-120001),dict(received_at_ms=self.t['created_at_ms']+1),
                     dict(status=503),dict(transport_complete=False),dict(response_sha256='wrong'),dict(endpoint='wrong')]:
            auth=copy.deepcopy(self.auth);auth['sources']['imoexf'].update(edit)
            with self.subTest(edit=edit),self.assertRaises(c.Hold):self.plan(auth)
    def test_night_only_start_and_insufficient_post_open_refused(self):
        for edit in [dict(start_ms=c.ms('2026-11-30T22:00:00Z')),dict(normal_stop_ms=c.ms('2026-12-01T04:59:59Z'))]:
            with self.subTest(edit=edit),self.assertRaises(c.Hold):r.phase_plan(self.auth,dict(self.t,**edit),self.c)
    def test_no_cross_midnight_positive_session(self):
        def mutate(raw):raw['sessions'][0]['interval']['end_time']='2026-12-01T01:00:00Z'
        with self.assertRaises(c.Hold):self.plan(self.alter('imoexf',mutate))
    def test_subsecond_gap_cannot_be_rounded_to_known_quiet(self):
        def mutate(raw):raw['sessions'][2]['interval']['start_time']='2026-11-30T21:00:00.000000001Z'
        with self.assertRaisesRegex(c.Hold,'SUBSECOND'):self.plan(self.alter('imoexf',mutate))

class Inventory(unittest.TestCase):
    def setUp(self):
        self.c=profile();self.t=c.timing(self.c,c.ms('2026-11-30T12:00:00Z'));self.auth=schedule(self.c,self.t)
        self.streams={}
        for lane,s in self.auth['sources'].items():self.streams.update(inventory(lane,s,self.t))
    def evaluate(self,edit=None,sealed=True):
        streams=copy.deepcopy(self.streams)
        if edit:edit(streams)
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=r.phase_plan(self.auth,self.t,self.c);witness=dict(observed_at_ms=self.t['normal_stop_ms']+1)
            (root/'trading-window.json').write_bytes(c.enc(plan));(root/'stop.json').write_bytes(c.enc(dict(roles=dict(md=dict(witness=witness)))))
            boundaries={key:dict(rows=len(rows),tail=rows[-1][0] if rows else None) for key,rows in streams.items() if isinstance(rows,list)}
            snap=dict(pagination_complete=sealed,truncated=False,writer_stop_witness_sha256=c.sha(c.enc(witness)),captured_at_ms=witness['observed_at_ms']+1,info={},streams=streams,boundaries=boundaries)
            (root/'redis-after-md-stop.json').write_bytes(c.enc(snap))
            return sa.evaluate(root,self.t,[],streams,self.t['start_ms'],self.t['normal_stop_ms']+1)
    def test_terminal_eod_and_next_day_positive_all_lanes(self):
        out=self.evaluate();self.assertEqual(out['issues'],[])
        self.assertTrue(all(v['terminal_rest_eod'] and v['next_open_ws_m1'] and v['status']=='OBSERVED' for v in out['lanes'].values()))
    def test_corrupt_one_lane_does_not_erase_other_lanes(self):
        def edit(s):s['finam_md_v1:'+c.RUN+':riz6:m10'][0][1]['values_sha256']='0'*64
        out=self.evaluate(edit);self.assertEqual(out['lanes']['riz6']['status'],'PARTIAL')
        self.assertEqual(out['lanes']['imoexf']['status'],'OBSERVED');self.assertEqual(out['lanes']['usdrubf']['status'],'OBSERVED')
    def test_incomplete_export_never_full_credit(self):
        out=self.evaluate(sealed=False);self.assertFalse(out['export_complete']);self.assertIn('PUBLIC_EXPORT_INCOMPLETE_OR_UNSEALED',out['issues'])
        self.assertTrue(all(v['status']=='PARTIAL' for v in out['lanes'].values()))
    def test_eod_hash_foreign_plan_and_frontier_changes_rejected(self):
        for key in ['slots_sha256','plan','frontier']:
            def edit(s):
                base='finam_md_v1:'+c.RUN+':imoexf'
                if key=='frontier':s[base+':m10-frontier']='{}';return
                item=s[base+':sessions'][1];value=c.decode(item[1]['payload'])
                if key=='plan':value['value']['plan']['labels']=[]
                else:value['value']['slots_sha256']='0'*64
                item[1]['payload']=sa.wire(value).decode();item[1]['values_sha256']=sa.session_hash(value)
            with self.subTest(key=key):self.assertTrue(self.evaluate(edit)['lanes']['imoexf']['issues'])
    def test_missing_new_data_is_partial_even_with_valid_eod(self):
        def edit(s):s['finam_md_v1:'+c.RUN+':usdrubf:m1']=[]
        out=self.evaluate(edit);self.assertIn('NEXT_OPEN_POSITIVE_DATA_NOT_PROVEN',out['lanes']['usdrubf']['issues'])

if __name__=='__main__':unittest.main()
