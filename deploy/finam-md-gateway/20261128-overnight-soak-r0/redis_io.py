"""Bounded RESP diagnostics for the NEW instance only; no administrative writes."""
import socket, time
from common import *
class Redis:
    def __init__(self,password):
        self.end=time.monotonic()+contract()['snapshot_budget_seconds'];self.remaining=8*1024*1024
        self.s=socket.create_connection(('127.0.0.1',PORT),timeout=2);self.f=self.s.makefile('rb')
        self.command('AUTH','md_reader',password);self.command('SELECT','15')
    def read(self,depth=0):
        need(depth<16 and time.monotonic()<self.end,'RESP_DEPTH_OR_BUDGET');self.s.settimeout(max(.01,min(2,self.end-time.monotonic())))
        row=self.f.readline(8193);need(row.endswith(b'\r\n') and len(row)<=8192,'RESP_LINE')
        self.remaining-=len(row);need(self.remaining>=0,'RESP_PAGE_BYTES')
        kind,data=row[:1],row[1:-2]
        if kind==b'+':return data
        if kind==b'-':raise Hold('REDIS_REPLY_ERROR')
        if kind==b':':return int(data)
        if kind==b'$':
            n=int(data);need(-1<=n<=524288,'RESP_BULK_BOUND')
            if n<0:return None
            self.remaining-=n+2;need(self.remaining>=0,'RESP_PAGE_BYTES')
            raw=self.f.read(n);need(len(raw)==n and self.f.read(2)==b'\r\n','RESP_COMPLETE');return raw
        need(kind==b'*','RESP_TYPE');n=int(data);need(0<=n<=20000,'RESP_ARRAY_BOUND')
        return [self.read(depth+1) for _ in range(n)]
    def command(self,*args):
        need(time.monotonic()<self.end,'REDIS_OBSERVER_BUDGET')
        self.remaining=8*1024*1024
        values=[str(v).encode() for v in args]
        self.s.sendall(b'*'+str(len(values)).encode()+b'\r\n'+b''.join(b'$'+str(len(v)).encode()+b'\r\n'+v+b'\r\n' for v in values))
        return self.read()
    def close(self):self.f.close();self.s.close()
def stream_id(raw):
    value=raw.decode() if isinstance(raw,bytes) else raw
    need(re.fullmatch(r'\d{1,20}-\d{1,20}',value) is not None,'REDIS_STREAM_ID')
    return tuple(map(int,value.split('-')))

def page_rows(rows):
    result=[]
    for rid,kv in rows:
        stream_id(rid);need(len(kv)==4 and len(set(kv[::2]))==2,'REDIS_ROW_FIELDS')
        fields={kv[n].decode():kv[n+1].decode() for n in range(0,len(kv),2)}
        need(set(fields)=={'payload','values_sha256'} and re.fullmatch('[0-9a-f]{64}',fields['values_sha256']) is not None,'REDIS_PUBLIC_FIELDS')
        need(len(fields['payload'].encode())<=262144,'REDIS_PAYLOAD_BOUND');decode(fields['payload'])
        result.append([rid.decode(),fields])
    return result

def snapshot_from(r,c):
    streams={};boundaries={};total=0
    for instrument in ['imoexf','usdrubf','riz6']:
        base='finam_md_v1:'+RUN+':'+instrument
        frontier=r.command('GET',base+':m10-frontier')
        for suffix in ['m1','m10','sessions']:
            key=base+':'+suffix;tail=r.command('XREVRANGE',key,'+','-','COUNT',1);count=r.command('XLEN',key)
            need(type(count) is int and 0<=count<=c['snapshot_row_caps'][suffix],'PUBLIC_SNAPSHOT_ROW_CAP')
            need(len(tail)==int(count>0),'PUBLIC_SNAPSHOT_TAIL');rows=[];cursor='-'
            end=tail[0][0].decode() if tail else '+'
            while count and len(rows)<count:
                page=page_rows(r.command('XRANGE',key,cursor,end,'COUNT',c['snapshot_page_rows']))
                need(0<len(page)<=c['snapshot_page_rows'],'PUBLIC_SNAPSHOT_INCOMPLETE_PAGE')
                previous=stream_id(rows[-1][0]) if rows else (-1,-1)
                for item in page:
                    current=stream_id(item[0]);need(previous<current<=stream_id(end),'PUBLIC_SNAPSHOT_ORDER');previous=current
                    total+=len(enc(item));need(total<=c['snapshot_max_bytes'],'PUBLIC_SNAPSHOT_SIZE')
                rows+=page;need(len(rows)<=count,'PUBLIC_SNAPSHOT_COUNT_CHANGED');cursor='('+rows[-1][0]
            need(r.command('XLEN',key)==count and r.command('XREVRANGE',key,'+','-','COUNT',1)==tail,'PUBLIC_SNAPSHOT_CHANGED')
            need(not tail or rows[-1]==page_rows(tail)[0],'PUBLIC_SNAPSHOT_TAIL_CHANGED')
            streams[key]=rows;boundaries[key]=dict(rows=count,tail=end if tail else None)
        need(r.command('GET',base+':m10-frontier')==frontier,'PUBLIC_SNAPSHOT_FRONTIER_CHANGED')
        streams[base+':m10-frontier']=None if frontier is None else frontier.decode()
    info={kind:r.command('INFO',kind).decode() for kind in ['persistence','stats','memory','cpu']}
    value=dict(schema='finam.md.public-snapshot.v2',run_id=RUN,captured_at_ms=now(),db=15,port=PORT,
        streams=streams,boundaries=boundaries,info=info,reader_only=True,truncated=False,
        pagination_complete=True,body_bytes=total,export_bounds=dict(page_rows=c['snapshot_page_rows'],row_caps=c['snapshot_row_caps'],max_bytes=c['snapshot_max_bytes']))
    need(len(enc(value))<=c['snapshot_max_bytes'],'PUBLIC_SNAPSHOT_SIZE')
    return value

def public_snapshot():
    private=decode(trusted(TMP/'control.private.json'));r=Redis(private['reader'])
    try:
        return snapshot_from(r,contract())
    finally:r.close()
