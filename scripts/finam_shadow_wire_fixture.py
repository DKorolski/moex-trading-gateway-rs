"""Extract exact captured canonical wire; independent M1->model control projection.

No candidate/Rust projection imports, broker requests, timestamp rewriting or
canonical regeneration. Writes only a new explicitly requested fixture folder.
"""
import argparse
from datetime import datetime,timezone,timedelta
from decimal import Decimal
import hashlib
import json
from pathlib import Path

def sha(raw):return hashlib.sha256(raw).hexdigest()
def rows(value):
    return [[i,dict(zip(f[::2],f[1::2])) if isinstance(f,list) else f] for i,f in value]
def control(case):
    plans={};eods=set()
    for _,f in case['sessions']:
        value=json.loads(f['payload'])
        if value['kind']=='plan':plans[value['value']['day_start_ms']]=value['value']
        elif value['kind']=='eod':eods.add(value['value']['plan']['day_start_ms'])
    expected=[]
    for row_id,fields in case['slots']:
        s=json.loads(fields['payload']);p=plans[s['day_start_ms']]
        if s['day_start_ms']!=case['target_day_start_ms']:continue
        assert s['instrument']=='imoexf' and s['close_ms']==s['open_ms']+600000
        at=datetime.fromtimestamp(s['open_ms']/1000,timezone.utc)
        label=(at+timedelta(hours=3)).replace(tzinfo=None).isoformat(timespec='seconds')
        phase=None
        for session in json.loads(p['calendar']['raw_body'])['sessions']:
            start=datetime.fromisoformat(session['interval']['start_time'].replace('Z','+00:00'))
            end=datetime.fromisoformat(session['interval']['end_time'].replace('Z','+00:00'))
            if start<=at<end:phase=session['type']
        role='preopen_context' if phase=='OPENING_AUCTION' and label.endswith('T06:50:00') else 'regular'
        minutes=sorted(s['m1'],key=lambda m:m['open_ms'])
        if not minutes:
            assert s['bar'] is None
            value=dict(kind='confirmed_empty',label=label)
        else:
            assert all(m['instrument']=='imoexf' and s['open_ms']<=m['open_ms']<s['close_ms'] for m in minutes)
            # Intentionally ignore s.bar OHLCV: derive independently from M1.
            value=dict(kind='bar',bar=dict(ts_local=label,open=float(Decimal(minutes[0]['open'])),
                high=float(max(Decimal(m['high']) for m in minutes)),low=float(min(Decimal(m['low']) for m in minutes)),
                close=float(Decimal(minutes[-1]['close'])),volume=float(sum((Decimal(m['volume']) for m in minutes),Decimal(0)))))
            b=s['bar'];assert b['instrument']==dict(symbol='IMOEXF',venue_symbol='IMOEXF@RTSX',exchange='Moex',market='Futures')
            assert b['timeframe_sec']==600 and b['is_final']
            assert datetime.fromisoformat(b['open_ts'].replace('Z','+00:00'))==at
        expected.append(dict(id=row_id,role=role,terminal=s['open_ms']==p['labels'][-1],input=value))
    labels=[json.loads(f['payload'])['open_ms'] for _,f in case['slots'] if json.loads(f['payload'])['day_start_ms']==case['target_day_start_ms']]
    assert labels==plans[case['target_day_start_ms']]['labels'][:len(labels)]
    return dict(rows=expected,sealed=case['target_day_start_ms'] in eods)

def main():
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('--native-9b',type=Path,required=True);ap.add_argument('--qualified-snapshot',type=Path,required=True);ap.add_argument('--output',type=Path,required=True)
    args=ap.parse_args();cases=[];provenance=[]
    for label,path in [('native-9b-exact-prefix',args.native_9b),('retained-terminal-qualified-by-9b-and-129',args.qualified_snapshot)]:
        raw=path.read_bytes();data=json.loads(raw);streams=data.get('streams',data)
        suffix=':imoexf:m10';root=next(k[:-len(suffix)] for k in streams if k.endswith(suffix))
        case=dict(id=label,sessions=rows(streams[root+':imoexf:sessions']),slots=rows(streams[root+':imoexf:m10']),frontier=streams[root+':imoexf:m10-frontier'])
        case['target_day_start_ms']=json.loads(case['sessions'][0][1]['payload'])['value']['day_start_ms']
        case['expected']=control(case);cases.append(case)
        provenance.append(dict(case=label,source_file=path.name,source_sha256=sha(raw),original_namespace=root,
            origin='Exact 9b fixture driver canonical-before' if label.startswith('native-9b') else 'Original bb6 overnight raw canonical retained verbatim in ACCEPTED 9b/129 Linux qualification; not claimed as newly produced by 9b',
            canonical_payloads_modified=False,wrapper='Dataset/started/namespace supplied ONLY by owned test Redis; not a historical auth/durability receipt'))
    args.output.mkdir(parents=True,exist_ok=False)
    body=(json.dumps(dict(schema='finam.captured-canonical-wire.v1',cases=cases),ensure_ascii=False,separators=(',',':'))+'\n').encode()
    (args.output/'wire.json').write_bytes(body)
    (args.output/'PROVENANCE.json').write_text(json.dumps(dict(fixture_sha256=sha(body),cases=provenance,control='Independent Python Decimal M1 aggregation; never calls VerifiedDay.model_input',production_calls=0,live_credit=False),indent=2)+'\n')
    print(json.dumps(dict(bytes=len(body),sha256=sha(body),cases=[dict(id=c['id'],rows=len(c['expected']['rows']),sealed=c['expected']['sealed']) for c in cases])))
if __name__=='__main__':main()
