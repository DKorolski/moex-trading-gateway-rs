"""Ready receipts and operating interval; never a canonical M10 admission."""
from common import *

def trading_window(auth,t):
    result={};symbols=dict(imoexf='IMOEXF@RTSX',usdrubf='USDRUBF@RTSX',riz6='RIZ6@RTSX')
    for name,symbol in symbols.items():
        s=auth['sources'][name]
        need(s.get('status')==200 and s.get('transport_complete') is True
            and sha(s['raw_body'].encode())==s['response_sha256'],'FRESH_SCHEDULE_UNAVAILABLE')
        need(0<=t['created_at_ms']-s['received_at_ms']<=120000,'FRESH_SCHEDULE_AGE')
        raw=decode(s['raw_body']);need(raw['symbol']==symbol,'SCHEDULE_SYMBOL')
        trading=[];closed=[]
        for row in raw['sessions']:
            kind=row['type'];interval=row['interval'];a,b=ms(interval['start_time']),ms(interval['end_time'])
            need(a<b,'SCHEDULE_RANGE')
            if kind in ['EARLY_TRADING','CORE_TRADING','LATE_TRADING','OPENING_AUCTION','CLOSING_AUCTION']:trading.append((a,b))
            elif kind in ['CLOSED','CLEARING']:closed.append((a,b))
            else:raise Hold('SCHEDULE_UNKNOWN_SESSION')
        cursor=t['start_ms'];end=t['hard_deadline_ms']
        need(not any(a<end and b>cursor for a,b in closed),'CLEARING_OR_CLOSED_IN_SMOKE')
        for a,b in sorted(trading):
            if a<=cursor<b:cursor=max(cursor,b)
        need(cursor>=end,'INSUFFICIENT_TRADING_INTERVAL')
        result[name]=dict(symbol=symbol,covered_from_ms=t['start_ms'],covered_to_ms=end,
            calendar_response_sha256=s['response_sha256'],canonical_plan_admitted=False)
    return result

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
