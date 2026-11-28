"""Paired counterexamples for OVERNIGHT-R0-1..4; synthetic data only."""
import copy,json,tempfile,unittest
from pathlib import Path
import common as c,soak_analysis as a,recovery_observation as recovery
import test_soak
from test_support import row,value

def refresh_frontier(streams,lane):
    base='finam_md_v1:'+c.RUN+':'+lane;items=streams[base+':m10'];fp=c.decode(items[-1][1]['payload'])['plan_sha256']
    tail=[item for item in items if c.decode(item[1]['payload'])['plan_sha256']==fp];chain=c.sha(b'finam.md.m10-prefix.v1')
    for rid,fields in tail:chain=a.digest([chain,rid,fields['values_sha256'],c.sha(fields['payload'].encode())])
    streams[base+':m10-frontier']=c.enc(dict(plan=fp,count=len(tail),tail=tail[-1][0],chain=chain)).decode()

def short_next_day(streams,lanes=('imoexf','usdrubf','riz6')):
    for lane in lanes:
        base='finam_md_v1:'+c.RUN+':'+lane;items=streams[base+':m10']
        day=max(c.decode(item[1]['payload'])['day_start_ms'] for item in items)
        streams[base+':m10']=[item for item in items if c.decode(item[1]['payload'])['day_start_ms']!=day]+[item for item in items if c.decode(item[1]['payload'])['day_start_ms']==day][:2]
        streams[base+':m1']=streams[base+':m1'][:1];refresh_frontier(streams,lane)

class DueInventory(unittest.TestCase):
    def setUp(self):self.case=test_soak.Inventory();self.case.setUp()
    def test_one_early_data_and_two_slots_no_long_observation_credit(self):
        out=self.case.evaluate(short_next_day)
        for lane in out['lanes'].values():
            self.assertEqual(lane['status'],'PARTIAL');self.assertTrue(lane['terminal_rest_eod'])
            self.assertEqual(lane['next_open_ws_m1'],1);self.assertEqual(lane['next_open_m10'],1)
            self.assertTrue(lane['next_day_accounting']['missing_labels'])
            self.assertTrue(lane['post_open_observation']['duration_reached'])
            self.assertIn('NEXT_DAY_DUE_M10_MISSING',lane['issues'])
    def test_bad_lane_keeps_healthy_peers_and_initial_eod(self):
        out=self.case.evaluate(lambda streams:short_next_day(streams,('usdrubf',)))
        self.assertEqual(out['lanes']['usdrubf']['status'],'PARTIAL')
        self.assertTrue(out['lanes']['usdrubf']['terminal_rest_eod'])
        for lane in ['imoexf','riz6']:self.assertEqual(out['lanes'][lane]['status'],'OBSERVED')
    def test_due_empty_rest_counts_without_synthetic_m1(self):
        def edit(streams):
            base='finam_md_v1:'+c.RUN+':imoexf';items=streams[base+':m10'];empty_proof=copy.deepcopy(c.decode(items[0][1]['payload'])['proof'])
            first=c.decode(streams[base+':m1'][0][1]['payload'])['open_ms'];streams[base+':m1']=streams[base+':m1'][:1]
            for item in items:
                slot=c.decode(item[1]['payload'])
                if slot['open_ms']<=first:continue
                slot.update(m1=[],bar=None,minute_bitmap=0,proof=copy.deepcopy(empty_proof));part=slot['proof']['evidence']['parts'][0]
                part.update(start=c.rfc(slot['open_ms']),end=c.rfc(slot['close_ms']),requested_at=c.rfc(slot['checked_at_ms']-1000),received_at=c.rfc(slot['checked_at_ms']))
                item[1].update(payload=a.wire(slot).decode(),values_sha256=a.slot_hash(slot))
            refresh_frontier(streams,'imoexf')
        lane=self.case.evaluate(edit)['lanes']['imoexf']
        self.assertEqual(lane['status'],'OBSERVED');self.assertGreater(lane['next_day_accounting']['rest_confirmed_empty'],0)
        self.assertEqual(lane['next_open_ws_m1'],1);self.assertEqual(lane['next_day_accounting']['missing_labels'],[])
    def test_close_admission_boundary_not_two_second_sla(self):
        plan=dict(labels=[0,600000]);slot=dict(open_ms=0,checked_at_ms=625000,plan_sha256=a.digest(plan),bar={},proof=dict(kind='ws'))
        self.assertEqual(a.due_inventory(plan,[slot],600999)['due_labels'],[])
        self.assertEqual(a.due_inventory(plan,[slot],601000)['missing_labels'],[0])
        self.assertEqual(a.due_inventory(plan,[slot],625000)['accounted_labels'],[0])

class RecoveryGenerations(unittest.TestCase):
    def rows(self,events):
        return [dict(sequence=n+1,event=e,connection_generation=g,at_ms=1000+n*100,timeframe_seconds=60,
            details=dict(last_open_ms=60000,confirmed_at_ms=1000+n*100)) for n,(e,g) in enumerate(events)]
    def ws(self,gen=2,origin='ws_observed'):
        return [dict(open_ms=60000,source=origin,connection_generation=gen,received_at_ms=1010,finalized_at_ms=1200)]
    def events(self,order):return [('TRANSPORT_LOST',1),('WS_CONNECTING',2)]+[(name,2) for name in order]+[('READY',2),('BAR_PUBLISHED',2)]
    def test_bind_resync_and_resync_bind_both_supported(self):
        for order in [('BARS_SUBSCRIPTION_BOUND','RESYNC_COMPLETED'),('RESYNC_COMPLETED','BARS_SUBSCRIPTION_BOUND')]:
            with self.subTest(order=order):
                out=recovery.stages(self.rows(self.events(order)),self.ws());self.assertTrue(out['reconnect_observed'])
                self.assertEqual(out['recovered_cycles'],1)
    def test_attempt_from_different_generation_cannot_be_borrowed(self):
        events=[('TRANSPORT_LOST',1),('WS_CONNECTING',2),('RESYNC_COMPLETED',3),('BARS_SUBSCRIPTION_BOUND',3),('READY',3),('BAR_PUBLISHED',3)]
        out=recovery.stages(self.rows(events),self.ws(3));self.assertFalse(out['reconnect_observed'])
        self.assertFalse(out['recovery_cycles'][0]['attempts'][-1]['attempt'])
    def test_failed_attempts_preserved_before_final_recovery(self):
        events=[('TRANSPORT_LOST',1),('WS_CONNECTING',2),('RESYNC_COMPLETED',2),('WS_CONNECTING',3),('RESYNC_COMPLETED',3),('BARS_SUBSCRIPTION_BOUND',3),('READY',3),('BAR_PUBLISHED',3)]
        out=recovery.stages(self.rows(events),self.ws(3));self.assertTrue(out['reconnect_observed']);self.assertEqual(out['failed_attempts'],1)
        self.assertEqual([s['generation'] for s in out['recovery_cycles'][0]['attempts']],[2,3])
    def test_rest_only_missing_retained_and_progress_before_ready_no_credit(self):
        events=self.events(('RESYNC_COMPLETED','BARS_SUBSCRIPTION_BOUND'))
        for ws in [[],self.ws(origin='rest_recovery'),self.ws(3)]:self.assertFalse(recovery.stages(self.rows(events),ws)['reconnect_observed'])
        events[-2:]=list(reversed(events[-2:]));self.assertFalse(recovery.stages(self.rows(events),self.ws())['reconnect_observed'])
    def test_missing_milestones_and_no_loss_not_exercised(self):
        events=self.events(('RESYNC_COMPLETED','BARS_SUBSCRIPTION_BOUND'))
        for missing in ['WS_CONNECTING','RESYNC_COMPLETED','BARS_SUBSCRIPTION_BOUND','READY']:
            self.assertFalse(recovery.stages(self.rows([(e,g) for e,g in events if e!=missing]),self.ws())['reconnect_observed'])
        self.assertEqual(recovery.stages([],self.ws())['reconnect'],'NOT_EXERCISED')

class ExportCredit(unittest.TestCase):
    def setUp(self):self.case=test_soak.Inventory();self.case.setUp()
    def modify(self,name,edit):
        def run(root):
            path=root/name;value=c.decode(path.read_bytes());edit(value);path.write_bytes(c.enc(value))
        return run
    def test_visible_file_cannot_override_failed_worker_or_hold(self):
        def failed(root):
            self.modify('stop.json',lambda value:value['roles']['md'].update(snapshot_saved=False))(root)
            (root/'snapshot-HOLD.json').write_bytes(c.enc(dict(status='INCOMPLETE_PUBLIC_EXPORT_NO_STOP_EXTENSION')))
        out=self.case.evaluate(evidence_edit=failed);self.assertFalse(out['export_complete'])
        self.assertTrue(all(lane['status']=='PARTIAL' and lane['terminal_rest_eod'] for lane in out['lanes'].values()))
    def test_hold_marker_vetoes_otherwise_successful_receipts(self):
        out=self.case.evaluate(evidence_edit=lambda root:(root/'snapshot-HOLD.json').write_bytes(b'{}'))
        self.assertFalse(out['export_complete']);self.assertEqual(out['export_error'],'EXPORT_HOLD_PRESENT')
    def test_missing_nonzero_not_joined_or_wrong_hash_completion_rejected(self):
        changes=[('worker_exit_code',1),('worker_joined',False),('snapshot_sha256','0'*64),('worker_receipt_sha256','0'*64)]
        for key,value in changes:
            with self.subTest(key=key):
                out=self.case.evaluate(evidence_edit=self.modify('snapshot-completion.json',lambda item:item.update({key:value})))
                self.assertFalse(out['export_complete'])
        out=self.case.evaluate(evidence_edit=lambda root:(root/'snapshot-completion.json').unlink());self.assertFalse(out['export_complete'])
    def test_late_completion_cannot_upgrade_present_file(self):
        def late(value):value['observed_mono_us']=value['redis_dispatch_mono_us']+1
        out=self.case.evaluate(evidence_edit=self.modify('snapshot-completion.json',late));self.assertFalse(out['export_complete'])
    def test_missing_saved_flag_and_partial_boundary_validation_no_credit(self):
        out=self.case.evaluate(evidence_edit=self.modify('stop.json',lambda value:value['roles']['md'].pop('snapshot_saved')))
        self.assertFalse(out['export_complete'])
        def broken(root):
            raw_path=root/'redis-after-md-stop.json';snap=c.decode(raw_path.read_bytes());snap.pop('boundaries');raw=c.enc(snap);raw_path.write_bytes(raw)
            worker=c.decode((root/'snapshot-worker.json').read_bytes());worker.update(snapshot_sha256=c.sha(raw),snapshot_bytes=len(raw));worker_raw=c.enc(worker);(root/'snapshot-worker.json').write_bytes(worker_raw)
            comp=c.decode((root/'snapshot-completion.json').read_bytes());comp.update(snapshot_sha256=c.sha(raw),snapshot_bytes=len(raw),worker_receipt_sha256=c.sha(worker_raw));(root/'snapshot-completion.json').write_bytes(c.enc(comp))
        out=self.case.evaluate(evidence_edit=broken);self.assertFalse(out['export_complete'])

class CalendarIntersection(unittest.TestCase):
    def make(self,mixed=False):
        case=test_soak.Inventory();case.setUp();base='finam_md_v1:'+c.RUN+':imoexf'
        entries=[c.decode(item[1]['payload']) for item in case.streams[base+':sessions']];plan=copy.deepcopy(entries[-1]['value'])
        source=plan['calendar'];schedule=c.decode(source['raw_body']);original=schedule['sessions'].pop()
        a0=c.ms(original['interval']['start_time']);b=c.ms(original['interval']['end_time'])
        phases=[('CORE_TRADING',a0,a0+60000),('CLOSED',a0+60000,a0+120000),('CORE_TRADING',a0+120000,b)]
        if mixed:phases=[('CORE_TRADING',a0,a0+60000),('CLOSED',a0+60000,a0+61000),('OPENING_AUCTION',a0+61000,a0+110000),('CLOSED',a0+110000,a0+120000),('CORE_TRADING',a0+120000,b)]
        schedule['sessions'] += [dict(type=k,interval=dict(start_time=c.rfc(x),end_time=c.rfc(y))) for k,x,y in phases]
        source['raw_body']=c.enc(schedule).decode();source.update(response_sha256=c.sha(source['raw_body'].encode()),declared_body_bytes=len(source['raw_body'].encode()))
        slot=copy.deepcopy(next(c.decode(item[1]['payload']) for item in case.streams[base+':m10'] if c.decode(item[1]['payload'])['open_ms']==a0))
        slot.update(plan_sha256=a.digest(plan),m1=[value('imoexf',a0+60000)],minute_bitmap=2)
        return plan,slot,phases
    def test_wholly_closed_minute_rejected_inside_nominal_m10(self):
        plan,slot,phases=self.make();a.plan_check(plan,'imoexf')
        with self.assertRaisesRegex(c.Hold,'SLOT_M1_NOT_ACTIVE'):a.slot_check(slot,plan,'imoexf')
    def test_partial_auction_overlap_allowed_not_fully_quiet(self):
        plan,slot,phases=self.make(mixed=True);a.plan_check(plan,'imoexf');a.slot_check(slot,plan,'imoexf')
        rows=a.phase_taxonomy([dict(kind='quiet' if k=='CLOSED' else 'auction' if k=='OPENING_AUCTION' else 'trading',start_ms=x,end_ms=y) for k,x,y in phases],slot['m1'])
        quiet=[r for r in rows if r['kind']=='quiet'];auction=[r for r in rows if r['kind']=='auction'][0]
        self.assertTrue(all(r['fully_contained_ws_m1']==0 for r in quiet));self.assertEqual(auction['observed_ws_m1'],1)
        self.assertEqual(auction['mixed_boundary_ws_m1'],1)

if __name__=='__main__':unittest.main()
