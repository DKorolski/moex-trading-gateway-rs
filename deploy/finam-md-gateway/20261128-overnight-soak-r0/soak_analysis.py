"""Per-lane phase evidence. Partial lanes never erase healthy lane evidence."""
from collections import Counter
from decimal import Decimal
from common import *
from readiness import day_start,whole_second
from recovery_observation import stages,unavailable_inventory_stages

def wire(value):return json.dumps(value,separators=(',',':'),ensure_ascii=False,allow_nan=False).encode()
def digest(value):return sha(wire(value))
def m1_hash(row):return digest([row[k] for k in ['instrument','open_ms','close_ms','open','high','low','close','volume']])
def slot_hash(row):return digest([row['instrument'],row['day_start_ms'],row['plan_sha256'],row['open_ms'],row['close_ms'],row['minute_bitmap'],[m1_hash(r) for r in row['m1']]])
def session_hash(row):
    v=row['value']
    if row['kind']=='plan':return digest(v)
    need(row['kind']=='eod','SESSION_KIND')
    return digest([v['schema'],v['scope'],digest(v['plan']),v['slots_sha256'],v['slot_count'],v['empty_labels'],v['complete_bars']])

def validate_m1(row,lane):
    need(row['schema']=='finam.md.closed-m1.v2' and row['instrument']==lane
        and row['open_ms']%60000==0 and row['close_ms']==row['open_ms']+60000
        and row['received_at_ms']<=row['finalized_at_ms'] and row['close_ms']+1000<=row['finalized_at_ms']
        and row['source'] in ('ws_observed','rest_recovery'),'M1_VALUE')
    v={k:Decimal(row[k]) for k in ['open','high','low','close','volume']}
    need(all(x.is_finite() for x in v.values()) and v['volume']>=0
        and v['low']<=min(v['open'],v['close'])<=max(v['open'],v['close'])<=v['high'],'M1_OHLCV')

def retained(streams,key,lane,kind):
    result=[];previous=(-1,-1)
    for rid,fields in streams.get(key,[]):
        parts=tuple(map(int,rid.split('-')));need(previous<parts,'INVENTORY_ORDER');previous=parts
        row=decode(fields['payload']);need(set(fields)=={'payload','values_sha256'},'INVENTORY_FIELDS')
        if kind=='m1':
            validate_m1(row,lane);expected=m1_hash(row);identity=(row['open_ms'],0)
        elif kind=='m10':expected=slot_hash(row);identity=(row['open_ms'],0)
        else:
            expected=session_hash(row);value=row['value'];day=value['day_start_ms'] if row['kind']=='plan' else value['plan']['day_start_ms']
            identity=(day,0 if row['kind']=='plan' else 1)
        need(expected==fields['values_sha256'] and parts==identity,'INVENTORY_HASH_OR_ID')
        result.append((rid,fields,row))
    return result

def plan_check(plan,lane):
    need(plan['schema']=='finam.md.session-plan.v1' and plan['instrument']==lane
        and day_start(plan['day_start_ms'])==plan['day_start_ms'],'PLAN_IDENTITY')
    source=plan['calendar'];raw=source['raw_body'].encode()
    need(sha(raw)==source['response_sha256'] and source['transport_complete'] is True and source['status']==200,'PLAN_CALENDAR_HASH')
    symbol=dict(imoexf='IMOEXF@RTSX',usdrubf='USDRUBF@RTSX',riz6='RIZ6@RTSX')[lane]
    need(source['endpoint']=='https://api.finam.ru/v1/assets/'+symbol+'/schedule' and source['symbol']==symbol
        and len(raw)<=65536 and (source['declared_body_bytes'] is None or source['declared_body_bytes']==len(raw))
        and 0<=ms(source['received_at'])-ms(source['requested_at'])<=5000
        and 0<=plan['admitted_at_ms']-ms(source['received_at'])<=86400000,'PLAN_CALENDAR_RECEIPT')
    schedule=decode(raw);need(schedule['symbol']==symbol,'PLAN_SYMBOL');labels=set();windows=[]
    for s in schedule['sessions']:
        kind=s['type'];need(kind in ['EARLY_TRADING','CORE_TRADING','LATE_TRADING','OPENING_AUCTION','CLOSING_AUCTION','CLOSED','CLEARING'],'PLAN_CALENDAR_KIND')
        a,b=whole_second(s['interval']['start_time']),whole_second(s['interval']['end_time']);need(a<b,'PLAN_CALENDAR_RANGE')
        cls=0 if kind in ('CLOSED','CLEARING') else 2 if kind in ('OPENING_AUCTION','CLOSING_AUCTION') else 1
        windows.append((a,b,cls))
        need(cls==0 or day_start(a)==day_start(b-1),'PLAN_CALENDAR_DAY')
        if kind not in ('CLOSED','CLEARING') and day_start(a)==plan['day_start_ms']:
            labels.update(range(a//600000*600000,b,600000))
    need(plan['labels']==sorted(labels) and 0<len(labels)<=144,'PLAN_LABELS')
    normalized=[]
    for a,b,kind in sorted(set(windows)):
        if normalized and a<normalized[-1][1]:need(kind==normalized[-1][2],'PLAN_CALENDAR_CONFLICT')
        if normalized and a<=normalized[-1][1] and kind==normalized[-1][2]:normalized[-1]=(normalized[-1][0],max(b,normalized[-1][1]),kind)
        else:normalized.append((a,b,kind))
    cursor=plan['labels'][0]
    for a,b,_ in normalized:
        if a<=cursor<b:cursor=b
    need(cursor>=plan['labels'][-1]+600000,'PLAN_CALENDAR_GAP')

def active_overlap(plan,opened,closed):
    schedule=decode(plan['calendar']['raw_body'])
    return any(s['type'] not in ('CLOSED','CLEARING')
        and whole_second(s['interval']['start_time'])<closed and whole_second(s['interval']['end_time'])>opened
        for s in schedule['sessions'])

def slot_check(slot,plan,lane):
    need(slot['schema']=='finam.md.m10-slot.v2' and slot['instrument']==lane
        and slot['day_start_ms']==plan['day_start_ms'] and slot['plan_sha256']==digest(plan)
        and slot['open_ms'] in plan['labels'] and slot['close_ms']==slot['open_ms']+600000
        and ms(slot['checked_at'])==slot['checked_at_ms']>=slot['close_ms']+1000,'SLOT_IDENTITY')
    rows=slot['m1'];need(len(rows)<=10,'SLOT_ROWS');bitmap=0;last=-1
    for row in rows:
        validate_m1(row,lane)
        need(last<row['open_ms'] and slot['open_ms']<=row['open_ms']<slot['close_ms']
            and row['candidate_at_ms']<=slot['checked_at_ms'],'SLOT_MINUTES')
        need(active_overlap(plan,row['open_ms'],row['close_ms']),'SLOT_M1_NOT_ACTIVE')
        last=row['open_ms'];bitmap|=1<<((last-slot['open_ms'])//60000)
    need(bitmap==slot['minute_bitmap'],'SLOT_BITMAP')
    bar=slot['bar'];need((bar is None)==(not rows),'SLOT_EMPTY')
    if rows:
        expected=dict(open=Decimal(rows[0]['open']),close=Decimal(rows[-1]['close']),
            high=max(Decimal(r['high']) for r in rows),low=min(Decimal(r['low']) for r in rows),volume=sum(Decimal(r['volume']) for r in rows))
        need(all(Decimal(bar[k])==v for k,v in expected.items()) and bar['is_final'] is True
            and bar['timeframe_sec']==600 and ms(bar['open_ts'])==slot['open_ms'] and ms(bar['close_ts'])==slot['close_ms'],'SLOT_AGGREGATION')
        symbol=dict(imoexf='IMOEXF',usdrubf='USDRUBF',riz6='RIZ6')[lane]
        need(bar['instrument']==dict(symbol=symbol,venue_symbol=symbol+'@RTSX',exchange='Moex',market='Futures')
            and bar['source_kind']==('LiveStream' if slot['proof']['kind']=='ws' else 'HistoricalPoll'),'SLOT_BAR_PROVENANCE')
    proof=slot['proof'];need(proof['kind'] in ('rest','ws'),'SLOT_PROOF')
    if proof['kind']=='rest':
        evidence=proof['evidence'];need(len(evidence['parts'])==1,'REST_PARTS')
        symbol=dict(imoexf='IMOEXF@RTSX',usdrubf='USDRUBF@RTSX',riz6='RIZ6@RTSX')[lane]
        known={}
        for part in evidence['parts']:
            need(part['status']==200 and part['transport_complete'] is True
                and sha(part['raw_body'].encode())==part['response_sha256'],'REST_RAW_HASH')
            need(part['method']=='GET' and part['endpoint']=='https://api.finam.ru/v1/instruments/'+symbol+'/bars'
                and part['symbol']==symbol and part['timeframe']=='TIME_FRAME_M1'
                and ms(part['start'])==slot['open_ms'] and ms(part['end'])==slot['close_ms']
                and ms(part['requested_at'])<=ms(part['received_at'])<=slot['checked_at_ms']
                and ms(part['received_at'])-ms(part['requested_at'])<=5000,'REST_REQUEST_IDENTITY')
            raw=part['raw_body'].encode();need(len(raw)<=65536 and (part['declared_body_bytes'] is None or part['declared_body_bytes']==len(raw)),'REST_BODY')
            response=decode(raw);need(response['symbol']==symbol and isinstance(response['bars'],list),'REST_RESPONSE')
            for bar_value in response['bars']:
                at=ms(bar_value['timestamp'])
                if not slot['open_ms']<=at<slot['close_ms']:continue
                need(bar_value.get('is_data_snapshot') is not True,'REST_SNAPSHOT')
                vals=tuple(Decimal(bar_value[k]['value']) for k in ['open','high','low','close','volume'])
                need(at not in known or known[at]==vals,'REST_CONFLICTING_TIMESTAMP');known[at]=vals
        actual={r['open_ms']:tuple(Decimal(r[k]) for k in ['open','high','low','close','volume']) for r in rows}
        need(actual==known,'REST_SLOT_VALUES')
    else:
        p=proof['evidence']
        need(rows and slot['open_ms']!=plan['labels'][-1] and p['generation']>0
            and p['from_ms']<=slot['open_ms'] and p['through_ms']>=slot['close_ms']
            and slot['close_ms']+1000<=p['observed_at_ms']<=slot['checked_at_ms']
            and all(r['source']=='ws_observed' and r['connection_generation']==p['generation'] for r in rows),'WS_PROOF')

def inventory(streams,lane):
    base='finam_md_v1:'+RUN+':'+lane
    m1=retained(streams,base+':m1',lane,'m1');slots=retained(streams,base+':m10',lane,'m10');sessions=retained(streams,base+':sessions',lane,'sessions')
    plans={};eods={};last_day=None;needs_eod=False
    for _,_,entry in sessions:
        value=entry['value'];plan=value if entry['kind']=='plan' else value['plan'];fp=digest(plan);day=plan['day_start_ms'];plan_check(plan,lane)
        if entry['kind']=='plan':
            need(not needs_eod and (last_day is None or last_day<day) and fp not in plans,'SESSION_LIFECYCLE')
            plans[fp]=plan;last_day=day;needs_eod=True
        else:
            need(needs_eod and day==last_day and fp in plans and plan==plans[fp],'EOD_PLAN')
            values=[s for _,_,s in slots if s['plan_sha256']==fp]
            need([s['open_ms'] for s in values]==plan['labels'] and value['slot_count']==len(values),'EOD_INVENTORY')
            empty=[s['open_ms'] for s in values if s['bar'] is None]
            need(value['schema']=='finam.md.eod-accounted.v2' and value['scope']=='retained_plan_inventory_only'
                and value['completed_at_ms']>=plan['labels'][-1]+601000
                and value['slots_sha256']==digest(values) and value['empty_labels']==empty
                and value['complete_bars']==(not empty),'EOD_HASH')
            eods[day]=value;needs_eod=False
    for _,_,s in slots:
        need(s['plan_sha256'] in plans,'SLOT_UNKNOWN_PLAN');slot_check(s,plans[s['plan_sha256']],lane)
    for fp,plan in plans.items():
        values=[s for _,_,s in slots if s['plan_sha256']==fp]
        need([s['open_ms'] for s in values]==plan['labels'][:len(values)],'SLOT_PREFIX')
    marker=streams.get(base+':m10-frontier')
    if slots:
        need(marker is not None,'FRONTIER_MISSING');marker=decode(marker);fp=slots[-1][2]['plan_sha256'];chain=sha(b'finam.md.m10-prefix.v1')
        tail=[x for x in slots if x[2]['plan_sha256']==fp]
        for rid,fields,_ in tail:chain=digest([chain,rid,fields['values_sha256'],sha(fields['payload'].encode())])
        need(marker==dict(plan=fp,count=len(tail),tail=tail[-1][0],chain=chain),'FRONTIER_CHAIN')
    return [v for _,_,v in m1],[v for _,_,v in slots],list(plans.values()),eods

def export_completion(data,t,stop,snap,raw):
    data=Path(data);md=stop['roles']['md'];witness=md['witness']
    need(md.get('snapshot_saved') is True and not md.get('export_error'),'EXPORT_WORKER_NOT_SUCCESSFUL')
    marker=data/'snapshot-HOLD.json'
    need(not marker.exists() and not marker.is_symlink(),'EXPORT_HOLD_PRESENT')
    worker_raw=(data/'snapshot-worker.json').read_bytes();worker=decode(worker_raw)
    completion=load(data/'snapshot-completion.json');wh=sha(enc(witness))
    need(worker['schema']=='finam.md.export-worker.v1' and completion['schema']=='finam.md.export-completion.v1'
        and worker['run_id']==completion['run_id']==t['run_id']==RUN
        and completion['boot_id']==t['boot_id'] and completion['timing_sha256']==sha(enc(t)),'EXPORT_COMPLETION_IDENTITY')
    need(worker['snapshot_name']==completion['snapshot_name']=='redis-after-md-stop.json'
        and worker['snapshot_sha256']==completion['snapshot_sha256']==sha(raw)
        and worker['snapshot_bytes']==completion['snapshot_bytes']==len(raw)
        and worker['writer_stop_witness_sha256']==completion['writer_stop_witness_sha256']==snap['writer_stop_witness_sha256']==wh
        and completion['worker_receipt_sha256']==sha(worker_raw),'EXPORT_COMPLETION_HASH')
    need(type(worker['worker_pid']) is int and worker['worker_pid']>0 and completion['worker_pid']==worker['worker_pid']
        and type(completion['worker_exit_code']) is int and completion['worker_exit_code']==0
        and completion['worker_joined'] is True,'EXPORT_COMPLETION_EXIT')
    dispatch=(t['redis_stop_ms']-t['wall_mono_offset_ms'])*1000
    need(completion['redis_dispatch_mono_us']==dispatch
        and completion['started_mono_us']<=worker['snapshot_durable_mono_us']<=completion['observed_mono_us']<=completion['budget_end_mono_us']<dispatch
        and 0<completion['budget_end_mono_us']-completion['started_mono_us']<=12000000,'EXPORT_COMPLETION_TIME')
    for item,wall,mono in [(worker,'snapshot_durable_at_ms','snapshot_durable_mono_us'),(completion,'observed_at_ms','observed_mono_us')]:
        need(abs(item[wall]-item[mono]//1000-t['wall_mono_offset_ms'])<=100,'EXPORT_COMPLETION_CLOCK')
    need(witness['observed_at_ms']<=snap['captured_at_ms']<=worker['snapshot_durable_at_ms']<=completion['observed_at_ms'],'EXPORT_COMPLETION_ORDER')
    return dict(snapshot_sha256=completion['snapshot_sha256'],worker_pid=completion['worker_pid'],worker_exit_code=0,
        completed_before_redis_dispatch=True,observed_at_ms=completion['observed_at_ms'])

def due_inventory(plan,slots,cutoff):
    # Same earliest admissible close+1s as the accepted Rust projection, not a
    # model latency SLA. Later checked_at is fine if retained before the cutoff.
    due=[label for label in plan['labels'] if label+601000<=cutoff]
    kept={s['open_ms']:s for s in slots if s['plan_sha256']==digest(plan) and s['checked_at_ms']<=cutoff}
    accounted=[label for label in due if label in kept]
    return dict(cutoff_ms=cutoff,close_admission_delay_ms=1000,due_labels=due,accounted_labels=accounted,
        missing_labels=[label for label in due if label not in kept],
        nonempty=sum(kept[label]['bar'] is not None for label in accounted),
        rest_confirmed_empty=sum(kept[label]['bar'] is None and kept[label]['proof']['kind']=='rest' for label in accounted))

def phase_taxonomy(phases,ws):
    result=[]
    for phase in phases:
        overlap=[r for r in ws if phase['start_ms']<r['close_ms'] and phase['end_ms']>r['open_ms']]
        full=[r for r in overlap if phase['start_ms']<=r['open_ms'] and r['close_ms']<=phase['end_ms']]
        result.append(dict(**phase,observed_ws_m1=len(overlap),fully_contained_ws_m1=len(full),
            mixed_boundary_ws_m1=len(overlap)-len(full),minute_counting='POSITIVE_OVERLAP_NON_ADDITIVE',
            classification='EXPECTED_QUIET_FROM_SCHEDULE_NOT_NO_TRADE_PROOF' if phase['kind']=='quiet' else 'ACTIVE_SPARSE_NO_SYNTHETIC_MINUTES'))
    return result

def evaluate(data,t,events,streams,start,end):
    issues=[];lanes={};complete=False;export_proof=None;export_error=None;snap=None
    try:
        raw=(Path(data)/'redis-after-md-stop.json').read_bytes();value=decode(raw)
        need(isinstance(value,dict) and isinstance(value.get('streams'),dict)
            and type(value.get('captured_at_ms')) is int,'SNAPSHOT_UNAVAILABLE')
        snap=value;stop=load(Path(data)/'stop.json')
        export_proof=export_completion(data,t,stop,snap,raw)
        need(snap['pagination_complete'] is True and snap['truncated'] is False,'EXPORT_INCOMPLETE_PAGE')
        expected={'finam_md_v1:'+RUN+':'+lane+':'+suffix for lane in ['imoexf','usdrubf','riz6'] for suffix in ['m1','m10','sessions']}
        need(set(snap['boundaries'])==expected and snap['streams']==streams,'EXPORT_BOUNDARY_SET')
        for key in expected:
            rows=streams[key];bound=snap['boundaries'][key]
            need(bound['rows']==len(rows) and bound['tail']==(rows[-1][0] if rows else None),'EXPORT_BOUNDARY_COUNT')
        complete=True
    except Exception as e:export_error=str(e) if isinstance(e,Hold) else type(e).__name__
    if not complete:issues.append('PUBLIC_EXPORT_INCOMPLETE_OR_UNSEALED')
    if snap is None:issues.append('SNAPSHOT_UNAVAILABLE')
    try:
        plan=load(Path(data)/'trading-window.json')
        need(plan['schema']=='finam.md.overnight-phase-plan.v1' and plan['run_id']==RUN
            and plan['timing']==t and plan['unknown_gaps_admitted'] is False,'PHASE_PLAN_IDENTITY')
    except Exception:
        return dict(issues=issues+['OVERNIGHT_PHASE_PLAN_UNAVAILABLE'],lanes={},export_complete=complete)
    for lane in ['imoexf','usdrubf','riz6']:
        out=dict(status='PARTIAL',issues=[],expected_phases=plan['lanes'].get(lane,{}).get('phases',[]))
        try:
            if snap is None:
                out.update(terminal_rest_eod=None,next_open_ws_m1=None,next_open_m10=None,eod_days=None,plan_days=None,
                    next_day_accounting=None,post_open_observation=None,phase_inventory=None,m10_source_mix=None,
                    revisions_vs_retained_m1=None,resource_info=None,missing_active_m1_not_assumed_zero=True,
                    auth_generations=sorted({r['details']['auth_generation'] for r in events if r['instrument']==lane and r['event']=='AUTH_READY'}),
                    recovery=unavailable_inventory_stages([r for r in events if r['instrument']==lane]))
                raise Hold('SNAPSHOT_UNAVAILABLE')
            p=plan['lanes'][lane];m1,slots,plans,eods=inventory(streams,lane)
            need(start is not None and end is not None,'OBSERVED_INTERVAL_UNPROVEN')
            ws=[r for r in m1 if r['source']=='ws_observed' and start<=r['open_ms']<r['close_ms']<=end
                and start<=r['received_at_ms']<=r['finalized_at_ms']<=end]
            after=[r for r in ws if p['next_trading_ms']<=r['open_ms']]
            initial=p['initial_day_start_ms'];terminal=[s for s in slots if s['open_ms']==p['terminal_m10_open_ms']]
            terminal_ok=bool(len(terminal)==1 and terminal[0]['proof']['kind']=='rest' and initial in eods)
            next_plans=[v for v in plans if v['day_start_ms']==p['next_day_start_ms']]
            next_slots=[s for s in slots if s['day_start_ms']==p['next_day_start_ms'] and s['open_ms']>=p['next_trading_ms'] and s['checked_at_ms']<=end]
            cutoff=min(end,snap['captured_at_ms']);accounting=None
            if next_plans:
                accounting=due_inventory(next_plans[0],slots,cutoff)
                if accounting['missing_labels']:out['issues'].append('NEXT_DAY_DUE_M10_MISSING')
            late=[r for r in events if r['instrument']==lane and r['event'] in ['SOURCE_HOLD','SECURITY_HOLD','EOD_INVENTORY_CONFLICT']]
            if not terminal_ok:out['issues'].append('TERMINAL_REST_EOD_NOT_PROVEN')
            if not (end>=p['required_observation_to_ms'] and after and next_plans and next_slots):out['issues'].append('NEXT_OPEN_POSITIVE_DATA_NOT_PROVEN')
            if late:out['issues'].append('LANE_HOLD_OBSERVED')
            recovery=stages([r for r in events if r['instrument']==lane],ws)
            if recovery['reconnect']=='LOSS_WITHOUT_CONFIRMED_RECOVERY':out['issues'].append('RECOVERY_LINEAGE_INCOMPLETE')
            taxonomy=phase_taxonomy(p['phases'],ws)
            out.update(status='OBSERVED' if not out['issues'] and complete else 'PARTIAL',terminal_rest_eod=terminal_ok,
                next_open_ws_m1=len(after),next_open_m10=len(next_slots),eod_days=sorted(eods),plan_days=[v['day_start_ms'] for v in plans],
                next_day_accounting=accounting,post_open_observation=dict(required_to_ms=p['required_observation_to_ms'],
                    actual_end_ms=end,duration_reached=end>=p['required_observation_to_ms'],data_return_observed=bool(after),
                    first_ws_open_ms=min((r['open_ms'] for r in after),default=None),last_ws_close_ms=max((r['close_ms'] for r in after),default=None),
                    last_m10_checked_at_ms=max((s['checked_at_ms'] for s in next_slots),default=None)),
                phase_inventory=taxonomy,auth_generations=sorted({r['details']['auth_generation'] for r in events if r['instrument']==lane and r['event']=='AUTH_READY'}),
                m10_source_mix=dict(Counter(s['proof']['kind'] for s in slots)),revisions_vs_retained_m1=sum(1 for s in slots for row in s['m1'] for old in m1
                    if row['open_ms']==old['open_ms'] and m1_hash(row)!=m1_hash(old)),
                missing_active_m1_not_assumed_zero=True,recovery=recovery,resource_info=snap.get('info',{}) if complete else {})
        except Exception as e:out['issues'].append(str(e) if isinstance(e,Hold) else type(e).__name__)
        issues += [lane+':'+v for v in out['issues']];lanes[lane]=out
    return dict(issues=sorted(set(issues)),lanes=lanes,export_complete=complete,export_completion=export_proof,export_error=export_error,
        models_attached=False,full_day_credit=False,alor_parity=False)
