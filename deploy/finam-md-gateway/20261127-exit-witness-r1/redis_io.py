"""Bounded RESP diagnostics for the NEW instance only; no administrative writes."""
import socket, time
from common import *
class Redis:
    def __init__(self,password):
        self.end=time.monotonic()+6
        self.s=socket.create_connection(('127.0.0.1',PORT),timeout=2);self.f=self.s.makefile('rb')
        self.command('AUTH','md_reader',password);self.command('SELECT','15')
    def read(self,depth=0):
        need(depth<16,'RESP_DEPTH');self.s.settimeout(max(.01,min(2,self.end-time.monotonic())))
        row=self.f.readline(8193);need(row.endswith(b'\r\n') and len(row)<=8192,'RESP_LINE')
        kind,data=row[:1],row[1:-2]
        if kind==b'+':return data
        if kind==b'-':raise Hold('REDIS_REPLY_ERROR')
        if kind==b':':return int(data)
        if kind==b'$':
            n=int(data);need(-1<=n<=16*1024*1024,'RESP_BULK_BOUND')
            if n<0:return None
            raw=self.f.read(n);need(len(raw)==n and self.f.read(2)==b'\r\n','RESP_COMPLETE');return raw
        need(kind==b'*','RESP_TYPE');n=int(data);need(0<=n<=20000,'RESP_ARRAY_BOUND')
        return [self.read(depth+1) for _ in range(n)]
    def command(self,*args):
        need(time.monotonic()<self.end,'REDIS_OBSERVER_BUDGET')
        values=[str(v).encode() for v in args]
        self.s.sendall(b'*'+str(len(values)).encode()+b'\r\n'+b''.join(b'$'+str(len(v)).encode()+b'\r\n'+v+b'\r\n' for v in values))
        return self.read()
    def close(self):self.f.close();self.s.close()
def public_snapshot():
    private=decode(trusted(TMP/'control.private.json'));r=Redis(private['reader'])
    try:
        streams={}
        for instrument in ['imoexf','usdrubf','riz6']:
            for suffix in ['m1','m10','sessions']:
                key='finam_md_v1:'+RUN+':'+instrument+':'+suffix
                rows=r.command('XRANGE',key,'-','+','COUNT',1442)
                need(len(rows)<=1441,'PUBLIC_SNAPSHOT_TRUNCATED')
                streams[key]=[[rid.decode(),{kv[n].decode():kv[n+1].decode() for n in range(0,len(kv),2)}] for rid,kv in rows]
            key='finam_md_v1:'+RUN+':'+instrument+':m10-frontier'
            value=r.command('GET',key);streams[key]=None if value is None else value.decode()
        info={kind:r.command('INFO',kind).decode() for kind in ['persistence','stats','memory','cpu']}
        value=dict(schema='finam.md.public-snapshot.v1',run_id=RUN,captured_at_ms=now(),db=15,port=PORT,
            streams=streams,info=info,reader_only=True,truncated=False)
        need(len(enc(value))<=16*1024*1024,'PUBLIC_SNAPSHOT_SIZE')
        return value
    finally:r.close()
