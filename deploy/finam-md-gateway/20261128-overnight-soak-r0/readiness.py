"""Known overnight phases; no inferred gaps and no canonical M10 admission."""
from common import *

def day_start(at):return ((at+10800000)//86400000)*86400000-10800000
def whole_second(raw):
    at=ms(raw);fraction=re.search(r'\.(\d+)',raw)
    need(fraction is None or int(fraction[1])==0,'SCHEDULE_SUBSECOND');return at

def phase_plan(auth,t,c=None):
    c=contract() if c is None else c
    result={};symbols=dict(imoexf='IMOEXF@RTSX',usdrubf='USDRUBF@RTSX',riz6='RIZ6@RTSX')
    for name,symbol in symbols.items():
        s=auth['sources'][name]
        need(s.get('status')==200 and s.get('transport_complete') is True
            and sha(s['raw_body'].encode())==s['response_sha256'],'FRESH_SCHEDULE_UNAVAILABLE')
        need(s.get('endpoint')=='https://api.finam.ru/v1/assets/'+symbol+'/schedule'
            and type(s.get('requested_at_ms')) is int and type(s.get('received_at_ms')) is int
            and 0<=s['received_at_ms']-s['requested_at_ms']<=5000
            and 0<=t['created_at_ms']-s['received_at_ms']<=120000,'FRESH_SCHEDULE_AGE')
        body=s['raw_body'].encode()
        need(0<len(body)<=65536 and (s.get('declared_body_bytes') is None or s['declared_body_bytes']==len(body)),'SCHEDULE_BODY')
        raw=decode(s['raw_body']);need(raw['symbol']==symbol,'SCHEDULE_SYMBOL')
        need(isinstance(raw.get('sessions'),list) and 0<len(raw['sessions'])<=512,'SCHEDULE_SESSIONS')
        windows=[]
        for row in raw['sessions']:
            kind=row['type'];interval=row['interval'];a,b=whole_second(interval['start_time']),whole_second(interval['end_time'])
            need(86400000<=a<b and b-a<=31*86400000 and a%1000==b%1000==0,'SCHEDULE_RANGE')
            if kind in ['EARLY_TRADING','CORE_TRADING','LATE_TRADING']:phase='trading'
            elif kind in ['OPENING_AUCTION','CLOSING_AUCTION']:phase='auction'
            elif kind in ['CLOSED','CLEARING']:phase='quiet'
            else:raise Hold('SCHEDULE_UNKNOWN_SESSION')
            need(phase=='quiet' or day_start(a)==day_start(b-1),'ACTIVE_CIVIL_DAY_RANGE')
            windows.append((a,b,phase,kind))
        begin,end=t['start_ms'],t['hard_deadline_ms'];points={begin,end}
        for a,b,_,_ in windows:
            if a<end and b>begin:points.update((max(a,begin),min(b,end)))
        points=sorted(points);phases=[]
        for a,b in zip(points,points[1:]):
            covering=[w for w in windows if w[0]<=a and w[1]>=b]
            kinds={w[2] for w in covering}
            need(len(kinds)==1,'SCHEDULE_UNKNOWN_OR_CONFLICTING_PHASE')
            kind=next(iter(kinds));types=sorted({w[3] for w in covering})
            if phases and phases[-1]['kind']==kind:
                phases[-1]['end_ms']=b;phases[-1]['session_types']=sorted(set(phases[-1]['session_types']+types))
            else:phases.append(dict(kind=kind,start_ms=a,end_ms=b,session_types=types))
        need(phases and phases[0]['kind'] in ('trading','auction'),'START_NOT_ACTIVE')
        day=day_start(begin)
        active=[w for w in windows if w[2]!='quiet' and day_start(w[0])==day]
        need(active,'INITIAL_DAY_UNAVAILABLE');last=max(w[1] for w in active)
        terminal=(last-1)//600000*600000
        next_active=[w for w in windows if w[2]!='quiet' and day_start(w[0])>day]
        next_trade=[w for w in next_active if w[2]=='trading']
        need(next_trade and next_active,'NEXT_TRADING_DAY_UNAVAILABLE')
        opening=min(w[0] for w in next_trade);reopen=min(w[0] for w in next_active)
        need(terminal+601000<reopen and any(p['kind']=='quiet' and p['start_ms']<=day+86400000<p['end_ms'] for p in phases),'OVERNIGHT_PHASE_UNAVAILABLE')
        required=opening+c['minimum_next_open_observation_seconds']*1000
        need(required<=t['normal_stop_ms'],'POST_OPEN_OBSERVATION_TOO_SHORT')
        result[name]=dict(symbol=symbol,phases=phases,initial_day_start_ms=day,
            terminal_m10_open_ms=terminal,next_day_start_ms=day_start(opening),
            next_active_ms=reopen,next_trading_ms=opening,required_observation_to_ms=required,
            calendar_response_sha256=s['response_sha256'],canonical_plan_admitted=False)
    return dict(schema='finam.md.overnight-phase-plan.v1',run_id=RUN,timing=t,lanes=result,
        unknown_gaps_admitted=False,models_attached=False)

def validate_ready(c,r,t,at):
    need(r['schema']=='finam.md.ready-receipt.v1' and r['run_id']==RUN and r['boot_id']==t['boot_id'],'READY_IDENTITY')
    need(0<=at-r['completed_at_ms']<=c['readiness_max_age_ms'],'READY_STALE')
    need(r['completed_at_ms']<=t['created_at_ms'] and t['created_at_ms']-r['completed_at_ms']<=10000,'READY_BEFORE_FREEZE')
    need(r['readonly'] is True and r['selected_account_sha256']==c['selected_account_sha256']
        and r['binding_sha256']==c['binding_sha256'],'READY_ACCOUNT')
    need(r['auth_expires_at_ms']-at>120000,'READY_AUTH_EXPIRED')
    need(r['inputs_validated'] is True and r['protected_equal'] is True and 0<=r['clock_uncertainty_ms']<=100,'READY_CHECKS')

def check_local_ready(c,t,at):
    r=load(DATA/'ready.json');validate_ready(c,r,t,at)
    need(sha(enc(r))==load(DATA/'stop-policy.json')['ready_sha256'],'READY_RECEIPT_CHANGED')
    need(boot()==r['boot_id'],'READY_BOOT_CHANGED')
    need(set(r['input_sha256'])=={'gateway.private.json','redis.conf','redis.acl'},'READY_INPUT_SET')
    for name,digest in r['input_sha256'].items():
        need(name in ['gateway.private.json','redis.conf','redis.acl'],'READY_INPUT_NAME')
        need(sha((TMP/name).read_bytes())==digest,'READY_INPUT_CHANGED')
    return r
