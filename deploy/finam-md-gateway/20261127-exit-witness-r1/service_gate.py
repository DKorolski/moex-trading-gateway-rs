"""In-unit final fence: manager scheduling delay cannot bypass caller checks."""
import os, sys
from common import *
def validate(role,p,at,mono_us,current_boot):
    need(role in ('md','redis') and p['unit']==unit(role),'GATE_ROLE')
    t=p['timing'];need(p['boot_id']==current_boot==t['boot_id'],'GATE_BOOT')
    mono=mono_us//1000;need(abs(at-mono-t['wall_mono_offset_ms'])<=100,'GATE_CLOCK')
    lo=t['start_ms'] if role=='md' else t['prepare_ms'];hi=t['start_before_ms'] if role=='md' else t['start_ms']
    need(lo<=at<hi and lo-t['wall_mono_offset_ms']<=mono<hi-t['wall_mono_offset_ms'],'GATE_WINDOW')
def main():
    role=sys.argv[1];need(role in ('md','redis'),'GATE_ROLE')
    path=TMP/('permit-'+role+'.json');protected(path);s=path.stat()
    need(s.st_nlink==1 and s.st_size<=16384 and s.st_mode&0o777==0o644,'GATE_FILE')
    raw=path.read_bytes();p=decode(raw);validate(role,p,now(),time.monotonic_ns()//1000,boot())
    c=contract();binary=INSTALL/'bin/finam-md-gateway' if role=='md' else Path('/usr/bin/redis-server')
    need(sha(binary.read_bytes())==(ELF if role=='md' else c['redis_binary_sha256']),'GATE_ELF')
    invocation=os.environ.get('INVOCATION_ID','');need(re.fullmatch('[0-9a-f]{32}',invocation) is not None,'GATE_INVOCATION')
    print(enc(dict(schema='finam.md.service-gate.v1',run_id=RUN,role=role,intent_id=p['intent_id'],
        invocation_id=invocation,at_ms=now(),mono_us=time.monotonic_ns()//1000,eligibility_check_only=True)).decode(),flush=True)
    need(path.read_bytes()==raw,'GATE_REVOKED')
    validate(role,p,now(),time.monotonic_ns()//1000,boot())
    args=[str(binary),'run',str(TMP/'gateway.private.json')] if role=='md' else [str(binary),str(TMP/'redis.conf')]
    os.execve(binary,args,{**ENV,'INVOCATION_ID':invocation})
if __name__=='__main__':
    try:main()
    except Exception:
        print('{"schema":"finam.md.service-gate.v1","status":"REFUSED_NO_EXEC"}',flush=True);raise SystemExit(1)
