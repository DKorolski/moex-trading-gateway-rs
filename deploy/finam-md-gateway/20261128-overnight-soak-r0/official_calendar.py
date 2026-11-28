"""Small pinned manual MOEX veto. No scraping/provider/manager calls in hot path.
Broker Schedule cannot override official closures or attest production resumption.
Future clearance is public reviewed data, not authority supplied by this module.
"""
import datetime as dt,hashlib,json,re
from pathlib import Path
from urllib.parse import urlsplit
from common import Hold

class CalendarHold(Hold):pass
def need(value,code):
    if not value:raise CalendarHold(code)
def ms(value):
    d=dt.datetime.fromisoformat(value.replace('Z','+00:00'));need(d.tzinfo is not None,'CALENDAR_TIMEZONE')
    return int(d.timestamp()*1000)
def local_date(at):return dt.datetime.fromtimestamp(at/1000,dt.timezone(dt.timedelta(hours=3))).date().isoformat()
def official_url(value):
    u=urlsplit(value);return u.scheme=='https' and u.hostname in ('moex.com','www.moex.com') and not u.username and not u.password and u.port in (None,443)
def window_dates(config):
    need(isinstance(config.get('start_corridor_begin'),str) and isinstance(config.get('start_corridor_end'),str),'CALENDAR_EXACT_WINDOW_NOT_CONFIGURED')
    first=ms(config['start_corridor_begin']);last=ms(config['start_corridor_end'])+config['duration_seconds']*1000
    a=dt.date.fromisoformat(local_date(first));b=dt.date.fromisoformat(local_date(last-1))
    need(0<config['duration_seconds']<=86400 and 0<last-first<=2*86400000,'CALENDAR_WINDOW_BOUND')
    return [(a+dt.timedelta(days=n)).isoformat() for n in range((b-a).days+1)]
def read_declaration(config,root):
    ref=config.get('official_calendar_veto',{})
    need(ref.get('file')=='official-calendar-veto.json' and re.fullmatch('[a-f0-9]{64}',ref.get('sha256','')) is not None,'OFFICIAL_CALENDAR_VETO_REQUIRED')
    p=Path(root)/ref['file'];need(not p.is_symlink(),'CALENDAR_SYMLINK')
    raw=p.read_bytes();need(0<len(raw)<=65536 and hashlib.sha256(raw).hexdigest()==ref['sha256'],'OFFICIAL_CALENDAR_PIN')
    def pairs(items):
        out={}
        for k,v in items:need(k not in out,'CALENDAR_DUPLICATE_JSON');out[k]=v
        return out
    value=json.loads(raw,object_pairs_hook=pairs,parse_constant=lambda _:(_ for _ in ()).throw(CalendarHold('CALENDAR_NONFINITE')))
    need(value['schema']=='finam.md.official-calendar-veto.v1' and value['market_scope']=='MOEX_DERIVATIVES'
        and value['timezone']=='Europe/Moscow','OFFICIAL_CALENDAR_SCOPE')
    return value
def require_allowed(config,at,root):
    value=read_declaration(config,root);dates=window_dates(config);forbidden=set()
    need(0<len(value['notices'])<=16,'OFFICIAL_NOTICE_COUNT')
    for notice in value['notices']:
        need(official_url(notice['url']) and notice['market_scope']=='MOEX_DERIVATIVES'
            and ms(notice['published_at'])<=ms(notice['checked_at'])<=at,'OFFICIAL_NOTICE_PROVENANCE')
        for day in notice['forbidden_production_dates']:
            need(dt.date.fromisoformat(day).isoformat()==day,'OFFICIAL_FORBIDDEN_DATE');forbidden.add(day)
    conflict=sorted(set(dates)&forbidden)
    need(not conflict,'CALENDAR_CONFLICT:'+','.join(conflict))
    proof=value['production_resumption']
    need(proof['status']=='CONFIRMED','OFFICIAL_RESUMPTION_UNCONFIRMED')
    checked=ms(proof['checked_at']);available=ms(proof['production_available_at']);until=ms(proof['valid_until'])
    need(official_url(proof['official_evidence_url']) and proof['market_scope']=='MOEX_DERIVATIVES'
        and checked<=at<until and available<=checked and local_date(checked)==local_date(available)==dates[0]
        and until<=ms(config['start_corridor_end'])+config['start_grace_seconds']*1000
        and set(dates)<=set(proof['covered_dates']),'OFFICIAL_RESUMPTION_SCOPE_OR_FRESHNESS')
    return dict(status='OFFICIAL_VETO_CLEAR_NOT_BROKER_ADMISSION',covered_dates=dates,checked_at=proof['checked_at'],
        declaration_sha256=config['official_calendar_veto']['sha256'],network_calls=0,operator_authority=False)
if __name__=='__main__':
    import sys
    root=Path(sys.argv[1]);config=json.loads((root/'contract.json').read_bytes())
    try:out=require_allowed(config,dt.datetime.now(dt.timezone.utc).timestamp()*1000,root)
    except Exception as error:
        print(json.dumps(dict(status='HOLD_DO_NOT_INSTALL_OR_ARM',reason=str(error) if isinstance(error,CalendarHold) else type(error).__name__,network_calls=0)));raise SystemExit(1)
    print(json.dumps(out))
