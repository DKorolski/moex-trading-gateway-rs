import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from consumer_binding_fixtures import BindingError,ContextHold,InjectedCrash,Checkpoint,ConsumerFixture,digest,encode,previous_context

class Contracts(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.labels=[600000,1200000,1800000]
        self.plan=dict(dataset='fixture-only',binding='b',nonce='n',instrument='imoexf',plan_sha256='plan',labels=self.labels,canonical_stream='fixture:m10')
        self.identity=dict(model='fixture-v1',params_sha256='p',mapping_sha256='map',session_rules_sha256='session',profile='weekday-only',consumer_live_from_open_ms=self.labels[0],**{k:self.plan[k] for k in ('dataset','binding','nonce','instrument','plan_sha256','canonical_stream')})
        self.checkpoint=Checkpoint(Path(self.temp.name)/'state.json',self.identity,self.labels,initialize=True)
        self.consumer=ConsumerFixture(self.checkpoint,self.plan,admission_mode='live')
        self.rows={v:dict(open_ms=v,close_ms=v+600000,plan_sha256='plan',instrument='imoexf',kind='bar',values_sha256=str(v),payload_sha256='payload'+str(v),close='100') for v in self.labels}
    def receipt(self,index=0,provenance='observed_publication',ack=True):
        r=self.rows[self.labels[index]];t=r['close_ms'];body=dict(schema='finam.md.m10-publication-receipt.v1',dataset='fixture-only',binding='b',nonce='n',
            instrument='imoexf',timeframe_seconds=600,canonical_stream='fixture:m10',canonical_id=str(r['open_ms'])+'-0',values_sha256=r['values_sha256'],
            payload_sha256=r['payload_sha256'],plan_sha256='plan',plan_index=index,open_ms=r['open_ms'],close_ms=t,
            confirmed_empty=r['kind']=='confirmed-empty',terminal_slot=index==2,instance='fixture-instance',provenance=provenance,producer_live_from_open_ms=self.labels[0],
            canonical_post_readback_at_ms=t+1100,receipt_prepared_at_ms=t+1150)
        return dict(receipt=body,receipt_payload=encode(body).decode(),body_sha256=digest(body),arrival_id=str(9000-index)+'-0',persistence_acknowledged_at_ms=t+1200 if ack else None,
            actual_available_at_ms=t+1250,verified_persistence_fixture_witness=ack)
    def test_exact_2000_and_2001_actual_admission_not_enqueue(self):
        self.consumer.notify(self.receipt());t=self.rows[self.labels[0]]['close_ms']
        self.assertEqual(self.consumer.step(self.rows,lambda:t+2000),'TIMELY_LIVE_FIXTURE_ADMISSION')
        self.consumer.notify(self.receipt(1));t=self.rows[self.labels[1]]['close_ms']
        self.assertEqual(self.consumer.step(self.rows,lambda:t+2001),'LATE_RECOVERY_CONTEXT_ONLY')
        state=self.checkpoint.read();self.assertEqual(state['model_state']['live_admissions'],1);self.assertEqual(state['model_state']['trade_executions'],0)
    def test_arrival_order_is_not_canonical_order(self):
        self.consumer.notify(self.receipt(2));self.consumer.notify(self.receipt(1));t=self.rows[self.labels[0]]['close_ms']
        self.assertEqual(self.consumer.step(self.rows,lambda:t+1500),'WAIT_RECEIPT');self.assertEqual(self.checkpoint.read()['next_index'],0)
        self.consumer.notify(self.receipt(0,'recovered_context_only'))
        self.assertEqual(self.consumer.step(self.rows,lambda:t+1500),'LATE_RECOVERY_CONTEXT_ONLY')
        self.assertEqual(self.checkpoint.read()['dedup'][0]['open_ms'],self.labels[0])
    def test_missing_canonical_no_skip_even_after_deadline(self):
        self.consumer.notify(self.receipt(1));del self.rows[self.labels[0]]
        self.assertEqual(self.consumer.step(self.rows,lambda:9999999),'WAIT_CANONICAL_NO_SKIP');self.assertEqual(self.checkpoint.read()['next_index'],0)
    def test_missing_receipt_resolved_context_then_old_recovery_no_second_effect(self):
        t=self.rows[self.labels[0]]['close_ms'];self.assertEqual(self.consumer.step(self.rows,lambda:t+2001),'MISSING_RECEIPT_CONTEXT_ONLY')
        before=self.checkpoint.read();self.consumer.notify(self.receipt(0,'recovered_context_only'))
        self.assertEqual(self.checkpoint.read(),before)
        self.consumer.notify(self.receipt(1));self.assertEqual(self.consumer.step(self.rows,lambda:self.rows[self.labels[1]]['close_ms']+1500),'TIMELY_LIVE_FIXTURE_ADMISSION')
        self.assertEqual(self.checkpoint.read()['model_state']['context_updates'],2)
    def test_receipt_duplicate_and_conflict(self):
        notice=self.receipt();self.consumer.notify(notice);self.consumer.notify(notice)
        bad=copy.deepcopy(notice);bad['receipt']['payload_sha256']='different';bad['body_sha256']=digest(bad['receipt'])
        with self.assertRaises(BindingError):self.consumer.notify(bad)
    def test_invalid_binding_and_fake_time_no_checkpoint(self):
        for key,value in [('binding','foreign'),('plan_sha256','foreign')]:
            n=self.receipt();n['receipt'][key]=value;n['body_sha256']=digest(n['receipt'])
            with self.assertRaises(BindingError):self.consumer.notify(n)
        self.consumer=ConsumerFixture(self.checkpoint,self.plan,admission_mode='live')
        n=self.receipt();n['persistence_acknowledged_at_ms']=0;self.consumer.notify(n)
        with self.assertRaises(BindingError):self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1500)
        self.assertEqual(self.checkpoint.read()['next_index'],0)
    def test_unproven_persistence_not_live(self):
        self.consumer.notify(self.receipt(ack=False));t=self.rows[self.labels[0]]['close_ms']
        self.assertEqual(self.consumer.step(self.rows,lambda:t+1500),'PERSISTENCE_UNPROVEN_CONTEXT_ONLY')
    def test_unknown_receipt_schema_and_provenance_are_closed(self):
        for key in ('schema','provenance'):
            n=self.receipt();n['receipt'][key]='unknown';n['body_sha256']=digest(n['receipt'])
            with self.assertRaises(BindingError):self.consumer.notify(n)
    def test_empty_and_terminal_are_accounting_not_invented_bar(self):
        self.rows[self.labels[0]]['kind']='confirmed-empty';self.consumer.notify(self.receipt())
        self.assertEqual(self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1500),'CONFIRMED_EMPTY_CONTEXT_ONLY')
        self.assertIsNone(self.checkpoint.read()['model_state']['last_close'])
        for i in (1,2):
            self.consumer.notify(self.receipt(i));self.consumer.step(self.rows,lambda i=i:self.rows[self.labels[i]]['close_ms']+2001)
        self.assertEqual(self.consumer.step(self.rows,lambda:9999999),'PLAN_COMPLETE');self.assertEqual(self.checkpoint.read()['model_state']['trade_executions'],0)
    def test_atomic_crash_before_rename_old_state_and_after_reply_loss_dedup(self):
        self.consumer.notify(self.receipt());clock=lambda:self.rows[self.labels[0]]['close_ms']+1500
        with self.assertRaises(InjectedCrash):self.consumer.step(self.rows,clock,'before-rename')
        self.assertEqual(self.checkpoint.read()['next_index'],0)
        with self.assertRaises(InjectedCrash):self.consumer.step(self.rows,clock,'after-durable-before-reply')
        restored=Checkpoint(self.checkpoint.path,self.identity,self.labels)
        self.assertEqual(restored.read()['next_index'],1);self.assertEqual(restored.read()['model_state']['live_admissions'],1)
        self.assertEqual(restored.read()['model_state']['trade_executions'],0)
    def test_after_rename_crash_does_not_reexecute_transition(self):
        self.consumer.notify(self.receipt());clock=lambda:self.rows[self.labels[0]]['close_ms']+1500
        with self.assertRaises(InjectedCrash):self.consumer.step(self.rows,clock,'after-rename')
        self.assertEqual(self.checkpoint.read()['next_index'],1)
    def test_independent_profile_checkpoint_cannot_be_rebound(self):
        self.consumer.notify(self.receipt());self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1500)
        with self.assertRaises(BindingError):Checkpoint(self.checkpoint.path,dict(self.identity,profile='DSVD-aware'),self.labels)
        for key in ('model','params_sha256','mapping_sha256','session_rules_sha256'):
            with self.assertRaises(BindingError):Checkpoint(self.checkpoint.path,dict(self.identity,**{key:'different'}),self.labels)
    def test_tampered_cursor_without_state_is_not_accepted(self):
        self.consumer.notify(self.receipt());self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1500)
        p=self.checkpoint.path;e=json.loads(p.read_bytes());e['body']['next_index']=2;e['sha256']=digest(e['body']);p.write_text(json.dumps(e))
        with self.assertRaises(BindingError):self.checkpoint.read()
    def test_missing_checkpoint_is_not_an_implicit_new_model(self):
        self.checkpoint.path.unlink()
        with self.assertRaises(ContextHold):self.checkpoint.read()
        with self.assertRaises(ContextHold):Checkpoint(self.checkpoint.path,self.identity,self.labels)
    def test_model_state_without_matching_dedup_rejected(self):
        p=self.checkpoint.path;e=json.loads(p.read_bytes());e['body']['model_state']['live_admissions']=100;e['sha256']=digest(e['body']);p.write_text(json.dumps(e))
        with self.assertRaises(BindingError):self.checkpoint.read()
    def test_checkpoint_schema_and_foreign_plan_identity_are_closed(self):
        for key in ('nonce','instrument','canonical_stream','dataset','binding','plan_sha256'):
            with self.assertRaises(BindingError):ConsumerFixture(self.checkpoint,dict(self.plan,**{key:'foreign'}))
        p=self.checkpoint.path;e=json.loads(p.read_bytes());e['body']['schema']='unknown';e['sha256']=digest(e['body']);p.write_text(json.dumps(e))
        with self.assertRaises(BindingError):self.checkpoint.read()
    def test_exact_raw_wire_hash_not_json_reencoding(self):
        n=self.receipt();n['receipt_payload']=json.dumps(n['receipt'],sort_keys=False,indent=2)
        with self.assertRaises(BindingError):self.consumer.notify(n)
        with self.assertRaises(ContextHold):self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1500)
        self.consumer=ConsumerFixture(self.checkpoint,self.plan,admission_mode='live')
        n['body_sha256']=hashlib.sha256(n['receipt_payload'].encode()).hexdigest()
        self.consumer.notify(n)
        self.assertEqual(self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1500),'TIMELY_LIVE_FIXTURE_ADMISSION')
    def test_caught_conflicting_receipt_is_terminal_not_old_live_fallback(self):
        good=self.receipt();self.consumer.notify(good);bad=copy.deepcopy(good);bad['receipt']['instance']='other'
        bad['receipt_payload']=encode(bad['receipt']).decode();bad['body_sha256']=digest(bad['receipt'])
        with self.assertRaises(BindingError):self.consumer.notify(bad)
        with self.assertRaises(ContextHold):self.consumer.notify(good)
        with self.assertRaises(ContextHold):self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900)
        self.assertEqual(self.checkpoint.read()['next_index'],0)
    def test_historical_first_append_inside_2s_is_context(self):
        n=self.receipt(provenance='historical_catchup');n['receipt']['producer_live_from_open_ms']=self.labels[1]
        n['receipt_payload']=encode(n['receipt']).decode();n['body_sha256']=digest(n['receipt']);self.consumer.notify(n)
        self.assertEqual(self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900),'PRODUCER_BOUNDARY_CONTEXT_ONLY')
        self.assertEqual(self.checkpoint.read()['model_state']['trade_executions'],0)
    def test_replay_or_warmup_inside_2s_is_not_live(self):
        for mode in ('replay','warmup'):
            cp=Checkpoint(Path(self.temp.name)/(mode+'.json'),self.identity,self.labels,initialize=True)
            consumer=ConsumerFixture(cp,self.plan,admission_mode=mode);consumer.notify(self.receipt())
            self.assertEqual(consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900),'WARMUP_REPLAY_CONTEXT_ONLY')
            self.assertEqual(cp.read()['model_state']['live_admissions'],0)
        path=Path(self.temp.name)/'default-warmup.json';cp=Checkpoint(path,self.identity,self.labels,initialize=True)
        consumer=ConsumerFixture(cp,self.plan);consumer.notify(self.receipt())
        self.assertEqual(consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900),'WARMUP_REPLAY_CONTEXT_ONLY')
    def test_old_receipt_without_boundary_never_mints_live(self):
        n=self.receipt();del n['receipt']['producer_live_from_open_ms'];n['receipt_payload']=encode(n['receipt']).decode();n['body_sha256']=digest(n['receipt'])
        self.consumer.notify(n);self.assertEqual(self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900),'PRODUCER_BOUNDARY_CONTEXT_ONLY')
    def test_consumer_straddling_start_context_and_timely_rest_current_live(self):
        ident=dict(self.identity,consumer_live_from_open_ms=self.labels[1])
        cp=Checkpoint(Path(self.temp.name)/'late-consumer.json',ident,self.labels,initialize=True)
        consumer=ConsumerFixture(cp,self.plan,admission_mode='live');consumer.notify(self.receipt())
        self.assertEqual(consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900),'WARMUP_REPLAY_CONTEXT_ONLY')
        # Canonical admission is trusted fixture data; REST is not itself a LIVE veto.
        self.rows[self.labels[1]]['proof_kind']='rest_confirmed';consumer.notify(self.receipt(1))
        self.assertEqual(consumer.step(self.rows,lambda:self.rows[self.labels[1]]['close_ms']+2000),'TIMELY_LIVE_FIXTURE_ADMISSION')
    def test_checkpoint_live_relabelled_as_replay_is_rejected(self):
        self.consumer.notify(self.receipt());self.consumer.step(self.rows,lambda:self.rows[self.labels[0]]['close_ms']+1900)
        p=self.checkpoint.path;e=json.loads(p.read_bytes());e['body']['dedup'][0]['delivery_mode']='replay';e['sha256']=digest(e['body']);p.write_text(json.dumps(e))
        with self.assertRaises(BindingError):self.checkpoint.read()
    def test_previous_context_actual_participation_eod_and_no_fallback(self):
        def s(day,**changes):return dict(date=day,instrument='imoexf',production_allowed=True,cancelled_or_test=False,actually_traded=True,
            instrument_participated=True,plan_verified=True,eod_verified=True,context_retained=True,**changes)
        sessions=[s('2026-12-04'),s('2026-12-06')]
        self.assertEqual(previous_context('2026-12-07',sessions,'weekday-only','imoexf'),'2026-12-04')
        self.assertEqual(previous_context('2026-12-07',sessions,'DSVD-aware','imoexf'),'2026-12-06')
        sessions[-1]['eod_verified']=False
        with self.assertRaises(ContextHold):previous_context('2026-12-07',sessions,'DSVD-aware','imoexf')
        sessions[-1]['instrument_participated']=False
        self.assertEqual(previous_context('2026-12-07',sessions,'DSVD-aware','imoexf'),'2026-12-04')
        cancelled=[s('2026-11-27'),s('2026-11-28'),s('2026-11-29')]
        for x in cancelled[1:]:x['cancelled_or_test']=True
        for profile in ('weekday-only','DSVD-aware'):self.assertEqual(previous_context('2026-11-30',cancelled,profile,'imoexf'),'2026-11-27')
if __name__=='__main__':unittest.main()
