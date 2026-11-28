"""Per-lane phase evidence. Partial lanes never erase healthy lane evidence."""
from collections import Counter
from decimal import Decimal
from common import *
from readiness import day_start,whole_second
from recovery_observation import stages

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

def evaluate(data,t,events,streams,start,end):
    issues=[];lanes={};complete=False
    try:
        snap=load(Path(data)/'redis-after-md-stop.json');stop=load(Path(data)/'stop.json')
        complete=(snap['pagination_complete'] is True and snap['truncated'] is False
            and snap['writer_stop_witness_sha256']==sha(enc(stop['roles']['md']['witness']))
            and snap['captured_at_ms']>=stop['roles']['md']['witness']['observed_at_ms'])
        expected={'finam_md_v1:'+RUN+':'+lane+':'+suffix for lane in ['imoexf','usdrubf','riz6'] for suffix in ['m1','m10','sessions']}
        complete=complete and set(snap['boundaries'])==expected and snap['streams']==streams
        for key in expected:
            rows=streams[key];bound=snap['boundaries'][key]
            complete=complete and bound['rows']==len(rows) and bound['tail']==(rows[-1][0] if rows else None)
    except Exception:pass
    if not complete:issues.append('PUBLIC_EXPORT_INCOMPLETE_OR_UNSEALED')
    try:
        plan=load(Path(data)/'trading-window.json')
        need(plan['schema']=='finam.md.overnight-phase-plan.v1' and plan['run_id']==RUN
            and plan['timing']==t and plan['unknown_gaps_admitted'] is False,'PHASE_PLAN_IDENTITY')
    except Exception:
        return dict(issues=issues+['OVERNIGHT_PHASE_PLAN_UNAVAILABLE'],lanes={},export_complete=complete)
    for lane in ['imoexf','usdrubf','riz6']:
        out=dict(status='PARTIAL',issues=[],expected_phases=plan['lanes'].get(lane,{}).get('phases',[]))
        try:
            p=plan['lanes'][lane];m1,slots,plans,eods=inventory(streams,lane)
            need(start is not None and end is not None,'OBSERVED_INTERVAL_UNPROVEN')
            ws=[r for r in m1 if r['source']=='ws_observed' and start<=r['open_ms']<r['close_ms']<=end
                and start<=r['received_at_ms']<=r['finalized_at_ms']<=end]
            after=[r for r in ws if p['next_trading_ms']<=r['open_ms']]
            initial=p['initial_day_start_ms'];terminal=[s for s in slots if s['open_ms']==p['terminal_m10_open_ms']]
            terminal_ok=bool(len(terminal)==1 and terminal[0]['proof']['kind']=='rest' and initial in eods)
            next_plans=[v for v in plans if v['day_start_ms']==p['next_day_start_ms']]
            next_slots=[s for s in slots if s['day_start_ms']==p['next_day_start_ms'] and s['open_ms']>=p['next_trading_ms'] and s['checked_at_ms']<=end]
            late=[r for r in events if r['instrument']==lane and r['event'] in ['SOURCE_HOLD','SECURITY_HOLD','EOD_INVENTORY_CONFLICT']]
            if not terminal_ok:out['issues'].append('TERMINAL_REST_EOD_NOT_PROVEN')
            if not (end>=p['required_observation_to_ms'] and after and next_plans and next_slots):out['issues'].append('NEXT_OPEN_POSITIVE_DATA_NOT_PROVEN')
            if late:out['issues'].append('LANE_HOLD_OBSERVED')
            recovery=stages([r for r in events if r['instrument']==lane],ws)
            if recovery['reconnect']=='LOSS_WITHOUT_CONFIRMED_RECOVERY':out['issues'].append('RECOVERY_LINEAGE_INCOMPLETE')
            taxonomy=[]
            for phase in p['phases']:
                observed=[r for r in ws if phase['start_ms']<=r['open_ms']<phase['end_ms']]
                taxonomy.append(dict(**phase,observed_ws_m1=len(observed),
                    classification='EXPECTED_QUIET_FROM_SCHEDULE_NOT_NO_TRADE_PROOF' if phase['kind']=='quiet' else 'ACTIVE_SPARSE_NO_SYNTHETIC_MINUTES'))
            out.update(status='OBSERVED' if not out['issues'] and complete else 'PARTIAL',terminal_rest_eod=terminal_ok,
                next_open_ws_m1=len(after),next_open_m10=len(next_slots),eod_days=sorted(eods),plan_days=[v['day_start_ms'] for v in plans],
                phase_inventory=taxonomy,auth_generations=sorted({r['details']['auth_generation'] for r in events if r['instrument']==lane and r['event']=='AUTH_READY'}),
                m10_source_mix=dict(Counter(s['proof']['kind'] for s in slots)),revisions_vs_retained_m1=sum(1 for s in slots for row in s['m1'] for old in m1
                    if row['open_ms']==old['open_ms'] and m1_hash(row)!=m1_hash(old)),
                missing_active_m1_not_assumed_zero=True,recovery=recovery,resource_info=snap.get('info',{}) if complete else {})
        except Exception as e:out['issues'].append(str(e) if isinstance(e,Hold) else type(e).__name__)
        issues += [lane+':'+v for v in out['issues']];lanes[lane]=out
    return dict(issues=sorted(set(issues)),lanes=lanes,export_complete=complete,
        models_attached=False,full_day_credit=False,alor_parity=False)
