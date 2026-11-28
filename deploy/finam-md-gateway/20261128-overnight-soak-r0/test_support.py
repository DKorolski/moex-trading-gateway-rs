"""Synthetic calendars and canonical inventories, never operator inputs."""
import copy
from common import *
import soak_analysis as sa

def profile():
    c=copy.deepcopy(contract());c.update(template_only=False,execution_dates_configured=True,duration_seconds=64800,
        hard_deadline_offset_seconds=64800,start_corridor_begin='2026-11-30T00:00:00Z',start_corridor_end='2026-11-30T20:00:00Z')
    return c

def schedule(c,t):
    begin=ms('2026-11-30T04:00:00Z');close=ms('2026-11-30T20:50:00Z');midnight=ms('2026-11-30T21:00:00Z')
    auction=ms('2026-12-01T03:50:00Z');opening=ms('2026-12-01T04:00:00Z');end=ms('2026-12-01T20:50:00Z')
    rows=[dict(type=k,interval=dict(start_time=rfc(a),end_time=rfc(b))) for k,a,b in [
        ('CORE_TRADING',begin,close),('CLEARING',close,midnight),('CLOSED',midnight,auction),
        ('OPENING_AUCTION',auction,opening),('CORE_TRADING',opening,end)]]
    sources={}
    for lane,symbol in [('imoexf','IMOEXF@RTSX'),('usdrubf','USDRUBF@RTSX'),('riz6','RIZ6@RTSX')]:
        raw=enc(dict(symbol=symbol,sessions=rows)).decode()
        sources[lane]=dict(endpoint='https://api.finam.ru/v1/assets/'+symbol+'/schedule',status=200,transport_complete=True,
            requested_at_ms=t['created_at_ms']-500,received_at_ms=t['created_at_ms']-100,
            declared_body_bytes=len(raw.encode()),raw_body=raw,response_sha256=sha(raw.encode()))
    return dict(sources=sources)

def value(lane,at):
    return dict(schema='finam.md.closed-m1.v2',instrument=lane,open_ms=at,close_ms=at+60000,
        open='1',high='2',low='1',close='2',volume='3',source='ws_observed',received_at_ms=at+1000,
        finalized_at_ms=at+61500,candidate_at_ms=at+61501,connection_generation=1)

def row(identity,payload,fingerprint):
    return [identity,dict(values_sha256=fingerprint,payload=sa.wire(payload).decode())]

def inventory(lane,source,t):
    from readiness import day_start
    raw=decode(source['raw_body']);days={}
    for s in raw['sessions']:
        if s['type'] in ('CLOSED','CLEARING'):continue
        a,b=ms(s['interval']['start_time']),ms(s['interval']['end_time']);days.setdefault(day_start(a),set()).update(range(a//600000*600000,b,600000))
    calendar=dict(endpoint=source['endpoint'],symbol=raw['symbol'],requested_at=rfc(source['requested_at_ms']),
        received_at=rfc(source['received_at_ms']),status=200,transport_complete=True,declared_body_bytes=source['declared_body_bytes'],
        response_sha256=source['response_sha256'],raw_body=source['raw_body'])
    base='finam_md_v1:'+RUN+':'+lane;out={base+':'+tf:[] for tf in ['m1','m10','sessions']}
    for index,(day,labels) in enumerate(sorted(days.items())):
        labels=sorted(labels);plan=dict(schema='finam.md.session-plan.v1',instrument=lane,day_start_ms=day,labels=labels,
            calendar=calendar,admitted_at_ms=t['created_at_ms']);fp=sa.digest(plan)
        session=dict(kind='plan',value=plan);out[base+':sessions'].append(row(str(day)+'-0',session,sa.session_hash(session)))
        chosen=labels if index==0 else [label for label in labels if label+601000<=t['normal_stop_ms']];slots=[];chain=sha(b'finam.md.m10-prefix.v1')
        for label in chosen:
            # Positive WS minute after the next trading opening. Other slots
            # are explicit REST-confirmed empty fixture intervals.
            m1=[value(lane,label)] if index==1 and label>=ms('2026-12-01T04:00:00Z') else []
            if m1:
                v=m1[0];out[base+':m1'].append(row(str(label)+'-0',v,sa.m1_hash(v)))
            checked=label+601500 if index else max(label+601500,t['start_ms']+2000)
            response=enc(dict(symbol=raw['symbol'],bars=[])).decode()
            proof=dict(kind='rest',evidence=dict(parts=[dict(method='GET',endpoint='https://api.finam.ru/v1/instruments/'+raw['symbol']+'/bars',
                symbol=raw['symbol'],timeframe='TIME_FRAME_M1',start=rfc(label),end=rfc(label+600000),requested_at=rfc(checked-1000),received_at=rfc(checked),
                status=200,transport_complete=True,raw_body=response,declared_body_bytes=len(response.encode()),response_sha256=sha(response.encode()))]))
            if m1:proof=dict(kind='ws',evidence=dict(generation=1,from_ms=label,through_ms=label+600000,observed_at_ms=label+601000))
            bar=dict(open='1',high='2',low='1',close='2',volume='3',is_final=True,timeframe_sec=600,open_ts=rfc(label),close_ts=rfc(label+600000)) if m1 else None
            if bar is not None:bar.update(instrument=dict(symbol=raw['symbol'].split('@')[0],venue_symbol=raw['symbol'],exchange='Moex',market='Futures'),source_kind='LiveStream')
            slot=dict(schema='finam.md.m10-slot.v2',instrument=lane,day_start_ms=day,plan_sha256=fp,open_ms=label,close_ms=label+600000,
                bar=bar,minute_bitmap=1 if m1 else 0,m1=m1,proof=proof,checked_at_ms=checked,checked_at=rfc(checked))
            # rfc is second precision; preserve an exact millisecond timestamp.
            slot['checked_at']=dt.datetime.fromtimestamp(checked/1000,dt.timezone.utc).isoformat(timespec='milliseconds').replace('+00:00','Z')
            item=row(str(label)+'-0',slot,sa.slot_hash(slot));out[base+':m10'].append(item);slots.append(slot)
            chain=sa.digest([chain,item[0],item[1]['values_sha256'],sha(item[1]['payload'].encode())])
        if index==0:
            eod=dict(schema='finam.md.eod-accounted.v2',scope='retained_plan_inventory_only',plan=plan,slots_sha256=sa.digest(slots),
                slot_count=len(slots),empty_labels=[s['open_ms'] for s in slots if s['bar'] is None],complete_bars=False,
                completed_at_ms=labels[-1]+602000)
            session=dict(kind='eod',value=eod);out[base+':sessions'].append(row(str(day)+'-1',session,sa.session_hash(session)))
        out[base+':m10-frontier']=enc(dict(plan=fp,count=len(slots),tail=str(chosen[-1])+'-0',chain=chain)).decode()
    return out

def export_fixture(root,t,streams,sealed=True):
    """Synthetic completion records; no claim of actual worker/fsync execution."""
    root=Path(root);at=t['normal_stop_ms'];offset=t['wall_mono_offset_ms']
    witness=dict(observed_at_ms=at+1)
    stop=dict(roles=dict(md=dict(witness=witness,snapshot_saved=True)))
    bounds={key:dict(rows=len(rows),tail=rows[-1][0] if rows else None) for key,rows in streams.items() if isinstance(rows,list)}
    wh=sha(enc(witness));snap=dict(pagination_complete=sealed,truncated=False,writer_stop_witness_sha256=wh,
        captured_at_ms=at+2,info={},streams=streams,boundaries=bounds)
    raw=enc(snap);(root/'redis-after-md-stop.json').write_bytes(raw)
    worker=dict(schema='finam.md.export-worker.v1',run_id=RUN,worker_pid=9001,snapshot_name='redis-after-md-stop.json',
        snapshot_sha256=sha(raw),snapshot_bytes=len(raw),writer_stop_witness_sha256=wh,
        snapshot_durable_mono_us=(at+3-offset)*1000,snapshot_durable_at_ms=at+3)
    worker_raw=enc(worker);(root/'snapshot-worker.json').write_bytes(worker_raw)
    completion=dict(schema='finam.md.export-completion.v1',run_id=RUN,boot_id=t['boot_id'],timing_sha256=sha(enc(t)),
        snapshot_name=worker['snapshot_name'],snapshot_sha256=sha(raw),snapshot_bytes=len(raw),writer_stop_witness_sha256=wh,
        worker_receipt_sha256=sha(worker_raw),worker_pid=9001,worker_exit_code=0,worker_joined=True,
        started_mono_us=(at+1-offset)*1000,observed_mono_us=(at+4-offset)*1000,observed_at_ms=at+4,
        budget_end_mono_us=(at+12000-offset)*1000,redis_dispatch_mono_us=(t['redis_stop_ms']-offset)*1000)
    (root/'snapshot-completion.json').write_bytes(enc(completion));(root/'stop.json').write_bytes(enc(stop))
    return snap,stop,worker,completion
