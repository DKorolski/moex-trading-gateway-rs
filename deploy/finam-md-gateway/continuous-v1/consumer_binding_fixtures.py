"""OFFLINE executable contract, not a Redis reader/model/order runtime.

Canonical records and trusted acknowledgement/clock witnesses are explicit test
inputs, never live config booleans. No sockets, FINAM, production paths or fills.
"""
import copy
import fcntl
import hashlib
import json
import os
from pathlib import Path
import tempfile

class BindingError(ValueError):pass
class ContextHold(BindingError):pass
class InjectedCrash(RuntimeError):pass
def encode(v):return json.dumps(v,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def digest(v):return hashlib.sha256(encode(v)).hexdigest()
def strict(raw):
    def pairs(items):
        result={}
        for k,v in items:
            if k in result:raise BindingError('duplicate key')
            result[k]=v
        return result
    return json.loads(raw,object_pairs_hook=pairs)

def previous_context(today,sessions,profile,instrument):
    from datetime import date
    if profile not in ('weekday-only','DSVD-aware'):raise BindingError('profile')
    eligible=[s for s in sessions if s['date']<today and s['production_allowed'] and not s['cancelled_or_test']
        and (profile=='DSVD-aware' or date.fromisoformat(s['date']).weekday()<5) and s['instrument']==instrument
        and s['actually_traded'] and s['instrument_participated']]
    if not eligible:raise ContextHold('required previous session absent')
    selected=max(eligible,key=lambda s:s['date'])
    if not selected['plan_verified'] or not selected['eod_verified'] or not selected['context_retained']:
        raise ContextHold('latest eligible context unavailable; no silent fallback')
    return selected['date']

class Checkpoint:
    """Fixture-only one-file atomic model state + cursor + dedup transaction."""
    def __init__(self,path,identity,labels,initialize=False):
        self.path=Path(path);self.identity=copy.deepcopy(identity);self.labels=list(labels)
        for key in ('model','params_sha256','mapping_sha256','session_rules_sha256'):
            if not isinstance(identity.get(key),str) or not identity[key]:raise BindingError('model identity')
        if self.path.is_symlink() or not self.path.parent.is_dir():raise BindingError('unsafe checkpoint')
        self._initial_missing=initialize and not self.path.exists()
        if self._initial_missing:self.commit(self.initial(),self.initial())
        else:self.read()
    def initial(self):
        return dict(schema='finam.offline.consumer-checkpoint.v1',identity=self.identity,next_index=0,dedup=[],
            model_state=dict(context_updates=0,live_admissions=0,trade_executions=0,last_close=None))
    def read(self):
        if not self.path.exists():
            if self._initial_missing:return self.initial()
            raise ContextHold('missing committed checkpoint; no implicit reseed')
        meta=self.path.lstat()
        if self.path.is_symlink() or meta.st_nlink!=1 or meta.st_mode&0o777!=0o600 or meta.st_size>1024*1024:raise BindingError('checkpoint metadata')
        e=strict(self.path.read_bytes());body=e['body']
        if body.get('schema')!='finam.offline.consumer-checkpoint.v1' or digest(body)!=e['sha256'] or body['identity']!=self.identity:raise BindingError('checkpoint schema/hash/identity')
        n=body['next_index']
        if not 0<=n<=len(self.labels) or len(body['dedup'])!=n or body['model_state']['context_updates']!=n:raise BindingError('checkpoint state/cursor gap')
        if [v['open_ms'] for v in body['dedup']]!=self.labels[:n]:raise BindingError('checkpoint canonical order')
        model=body['model_state'];live=sum(v['disposition']=='TIMELY_LIVE_FIXTURE_ADMISSION' for v in body['dedup'])
        close=next((v['close'] for v in reversed(body['dedup']) if v['close'] is not None),None)
        if model['live_admissions']!=live or model['trade_executions']!=0 or model['last_close']!=close:raise BindingError('model state/dedup mismatch')
        for item in body['dedup']:
            if item['disposition']=='TIMELY_LIVE_FIXTURE_ADMISSION':
                producer=item.get('producer_live_from_open_ms')
                if item.get('delivery_mode')!='live' or item.get('consumer_live_from_open_ms')!=self.identity['consumer_live_from_open_ms'] or item['open_ms']<self.identity['consumer_live_from_open_ms'] or not isinstance(producer,int) or item['open_ms']<producer or item.get('producer_provenance')!='observed_publication' or not item['open_ms']+600000<=item['consumer_admitted_at_ms']<=item['open_ms']+602000:
                    raise BindingError('checkpoint LIVE eligibility boundary')
        self._initial_missing=False
        return body
    def commit(self,prior,next_state,fault=None):
        lock=self.path.with_suffix('.fixture-lock')
        fd=os.open(lock,os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW,0o600)
        try:
            fcntl.flock(fd,fcntl.LOCK_EX|fcntl.LOCK_NB)
            if self.read()!=prior:raise BindingError('stale checkpoint writer')
            raw=encode(dict(body=next_state,sha256=digest(next_state)))
            if len(raw)>1024*1024:raise BindingError('checkpoint limit')
            temp_fd,temp=tempfile.mkstemp(prefix='.checkpoint-fixture-',dir=self.path.parent)
            with os.fdopen(temp_fd,'wb') as stream:
                os.fchmod(stream.fileno(),0o600);stream.write(raw);stream.flush();os.fsync(stream.fileno())
            if fault=='before-rename':raise InjectedCrash(fault)
            os.replace(temp,self.path)
            if fault=='after-rename':raise InjectedCrash(fault)
            directory=os.open(self.path.parent,os.O_RDONLY|os.O_DIRECTORY)
            try:os.fsync(directory)
            finally:os.close(directory)
            if self.path.read_bytes()!=raw:raise BindingError('checkpoint readback')
            if fault=='after-durable-before-reply':raise InjectedCrash(fault)
            return self.read()
        finally:fcntl.flock(fd,fcntl.LOCK_UN);os.close(fd)

class ConsumerFixture:
    """Arrival notifications never establish canonical sequence or model order."""
    def __init__(self,checkpoint,plan,admission_mode='warmup'):
        self.checkpoint=checkpoint;self.plan=copy.deepcopy(plan);self.notifications={};self.blocked=False
        if admission_mode not in ('live','warmup','replay'):raise BindingError('admission mode')
        self.admission_mode=admission_mode
        self.live_from=checkpoint.identity.get('consumer_live_from_open_ms')
        if not isinstance(self.live_from,int) or self.live_from%600000:raise BindingError('consumer cutover')
        labels=plan['labels']
        if not labels or len(labels)>144 or labels!=sorted(set(labels)) or any(v%600000 for v in labels):raise BindingError('Plan')
        if checkpoint.labels!=labels:raise BindingError('checkpoint/Plan')
        if checkpoint.identity.get('profile') not in ('weekday-only','DSVD-aware'):raise BindingError('checkpoint profile')
        for key in ('dataset','binding','nonce','instrument','plan_sha256','canonical_stream'):
            if checkpoint.identity.get(key)!=plan[key]:raise BindingError('checkpoint/Plan identity')
    def notify(self,notification):
        if self.blocked:raise ContextHold('terminal binding error; LIVE blocked')
        try:return self._notify(notification)
        except BindingError:
            self.blocked=True
            raise
        except (ValueError,KeyError,TypeError) as error:
            self.blocked=True
            raise BindingError('invalid receipt structure; terminal binding') from error
    def _notify(self,notification):
        n=copy.deepcopy(notification);body=n['receipt'];key=body['canonical_id']
        if body.get('schema')!='finam.md.m10-publication-receipt.v1' or body.get('provenance') not in ('observed_publication','recovered_context_only','historical_catchup'):
            raise BindingError('receipt schema/provenance')
        if body['dataset']!=self.plan['dataset'] or body['binding']!=self.plan['binding'] or body['nonce']!=self.plan['nonce'] or body['plan_sha256']!=self.plan['plan_sha256'] or body['instrument']!=self.plan['instrument'] or body['canonical_stream']!=self.plan['canonical_stream']:
            raise BindingError('foreign receipt binding')
        # Rust persists the exact serde JSON bytes, NOT sorted/re-encoded JSON.
        # An offline witness must verify that original payload before parsing.
        raw=n['receipt_payload'].encode('utf-8')
        if len(raw)>4096 or hashlib.sha256(raw).hexdigest()!=n['body_sha256'] or strict(raw)!=body:raise BindingError('receipt raw hash/body')
        old=self.notifications.get(key)
        if old and old['body_sha256']!=n['body_sha256']:raise BindingError('conflicting receipt, not a replacement')
        self.notifications.setdefault(key,n)
        return 'NOTIFICATION_ONLY'
    def _canonical(self,row,index):
        if row['open_ms']!=self.plan['labels'][index] or row['close_ms']!=row['open_ms']+600000 or row['plan_sha256']!=self.plan['plan_sha256']:
            raise BindingError('canonical/Plan order')
        if row['instrument']!=self.plan['instrument'] or row['kind'] not in ('bar','confirmed-empty'):
            raise BindingError('canonical binding')
    def _receipt(self,row,index,notice):
        body=notice['receipt'];expected=dict(instrument=row['instrument'],canonical_id=str(row['open_ms'])+'-0',
            timeframe_seconds=600,
            canonical_stream=self.plan['canonical_stream'],values_sha256=row['values_sha256'],payload_sha256=row['payload_sha256'],
            plan_index=index,open_ms=row['open_ms'],close_ms=row['close_ms'],confirmed_empty=row['kind']=='confirmed-empty',
            terminal_slot=index+1==len(self.plan['labels']))
        if any(body.get(k)!=v for k,v in expected.items()):raise BindingError('receipt/canonical mismatch')
        if not body['close_ms']<=body['canonical_post_readback_at_ms']<=body['receipt_prepared_at_ms']:
            raise BindingError('producer time order')
        return body
    def step(self,canonicals,clock,fault=None):
        if self.blocked:raise ContextHold('terminal binding error; LIVE blocked')
        try:return self._step(canonicals,clock,fault)
        except BindingError:
            self.blocked=True
            raise
    def _step(self,canonicals,clock,fault=None):
        prior=self.checkpoint.read();index=prior['next_index']
        if index==len(self.plan['labels']):return 'PLAN_COMPLETE'
        row=canonicals.get(self.plan['labels'][index])
        if row is None:return 'WAIT_CANONICAL_NO_SKIP'
        self._canonical(row,index);notice=self.notifications.get(str(row['open_ms'])+'-0')
        body=self._receipt(row,index,notice) if notice else None
        # Actual admission clock sampled AFTER all identity/receipt verification,
        # not reader wakeup/enqueue time. Trusted witness is fixture data only.
        admitted=clock()
        if admitted<row['close_ms']:raise BindingError('unclosed candle')
        if notice is None and row['kind']!='confirmed-empty' and admitted<=row['close_ms']+2000:return 'WAIT_RECEIPT'
        disposition='MISSING_RECEIPT_CONTEXT_ONLY'
        if row['kind']=='confirmed-empty':disposition='CONFIRMED_EMPTY_CONTEXT_ONLY'
        elif notice:
            ack=notice['persistence_acknowledged_at_ms'];available=notice['actual_available_at_ms']
            trusted=notice['verified_persistence_fixture_witness']
            if not trusted or ack is None:disposition='PERSISTENCE_UNPROVEN_CONTEXT_ONLY'
            elif not body['receipt_prepared_at_ms']<=ack<=available<=admitted:raise BindingError('ack/availability/admission time order')
            elif self.admission_mode!='live' or row['open_ms']<self.live_from:disposition='WARMUP_REPLAY_CONTEXT_ONLY'
            elif not isinstance(body.get('producer_live_from_open_ms'),int) or body['producer_live_from_open_ms']%600000 or row['open_ms']<body['producer_live_from_open_ms']:disposition='PRODUCER_BOUNDARY_CONTEXT_ONLY'
            elif body['provenance']!='observed_publication' or admitted>row['close_ms']+2000:disposition='LATE_RECOVERY_CONTEXT_ONLY'
            else:disposition='TIMELY_LIVE_FIXTURE_ADMISSION'
        next_state=copy.deepcopy(prior);next_state['next_index']+=1
        next_state['model_state']['context_updates']+=1
        if row['kind']=='bar':next_state['model_state']['last_close']=row['close']
        if disposition=='TIMELY_LIVE_FIXTURE_ADMISSION':next_state['model_state']['live_admissions']+=1
        # NO paper fills/position mutation, orders, retrospective execution or
        # callback before durable commit. This is not a strategy simulator.
        next_state['dedup'].append(dict(open_ms=row['open_ms'],values_sha256=row['values_sha256'],payload_sha256=row['payload_sha256'],
            close=row['close'] if row['kind']=='bar' else None,disposition=disposition,consumer_admitted_at_ms=admitted,
            delivery_mode=self.admission_mode,consumer_live_from_open_ms=self.live_from,
            producer_live_from_open_ms=body.get('producer_live_from_open_ms') if body else None,producer_provenance=body['provenance'] if body else None,
            receipt_sha256=notice['body_sha256'] if notice else None))
        self.checkpoint.commit(prior,next_state,fault)
        return disposition
