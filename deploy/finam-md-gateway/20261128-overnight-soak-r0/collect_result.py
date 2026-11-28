"""Future explicit read-only public result export; never starts or stops anything."""
import hashlib, io, json, shlex, subprocess, sys, tarfile
from pathlib import Path

CODE=r'''import hashlib,io,json,pathlib,stat,sys,tarfile,time
p=pathlib.Path;root=p('/var/lib/finam-md-gateway')/RUN
names=['installation.json','timing.json','arming.json','attempt.json','arm-attempt.json','ready.json',
 'trading-window.json','config-validation.json','clock-before.json','auth-calendar-before.json',
 'private-input-hashes.json','redis-before.json','redis-after-md-stop.json','start-md.json','start-redis.json',
 'intent-md.json','intent-redis.json','owner-md.json','owner-redis.json','launch.json','stop.json','emergency.json',
 'abort.json','snapshot-HOLD.json','snapshot-worker.json','snapshot-completion.json','protected-after.json','result.json','journal-md.txt','journal-redis.txt','gateway.jsonl','redis.log',
 'stop-policy.json','job-md.json','job-redis.json','start-uncertain-md.json','start-uncertain-redis.json','finish-rescue.json','safety-latches.json',
 'exit/exit-md.json','exit/exit-redis.json']
names += [f.relative_to(root).as_posix() for d in root.glob('stop-events-*') if d.is_dir() and not d.is_symlink() for f in d.glob('*.json')]
out={};total=0
for n in names:
 f=root/n
 if not f.exists():continue
 st=f.lstat();limit=256*1024*1024 if n=='redis-after-md-stop.json' else 64*1024*1024
 assert stat.S_ISREG(st.st_mode) and st.st_uid==0 and st.st_nlink==1 and st.st_size<=limit
 b=f.read_bytes();after=f.stat();assert (st.st_size,st.st_mtime_ns,st.st_ino)==(after.st_size,after.st_mtime_ns,after.st_ino),'mutable file; collect after STOP'
 out[n]=b;total+=len(b);assert total<=384*1024*1024
meta=json.dumps(dict(schema='finam.md.public-collection.v1',collected_at_ms=time.time_ns()//1000000,
 private_runtime_inputs_exported=False,aof_exported=False,result_available='result.json' in out,
 hashes={n:hashlib.sha256(b).hexdigest() for n,b in out.items()}),sort_keys=True).encode()
out['COLLECTION.json']=meta
with tarfile.open(fileobj=sys.stdout.buffer,mode='w|gz') as t:
 for n,b in sorted(out.items()):
  m=tarfile.TarInfo(n);m.mode=0o644;m.size=len(b);t.addfile(m,io.BytesIO(b))
'''
def main():
    out=Path(sys.argv[1]).resolve();out.mkdir(parents=True,exist_ok=False)
    ssh=['ssh','-T','-o','BatchMode=yes','-o','ConnectTimeout=12','-o','StrictHostKeyChecking=yes',
        '-i',str(Path.home()/'.ssh/id_rsa_lightnode'),'root@45.150.11.252']
    run=json.loads(Path(__file__).with_name('contract.json').read_bytes())['run_id']
    code='RUN='+repr(run)+'\n'+CODE
    raw=subprocess.check_output(ssh+[shlex.join(['python3','-B','-c',code])],timeout=300)
    (out/'public-result.tar.gz').write_bytes(raw)
    with tarfile.open(fileobj=io.BytesIO(raw),mode='r:gz') as t:
        for m in t:
            assert m.isfile() and not m.name.startswith('/') and '..' not in Path(m.name).parts
            p=out/m.name;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(t.extractfile(m).read())
    meta=json.loads((out/'COLLECTION.json').read_bytes())
    for n,h in meta['hashes'].items():assert hashlib.sha256((out/n).read_bytes()).hexdigest()==h
    print(json.dumps(dict(status='PUBLIC_RESULT_COLLECTED_NOT_ACCEPTED',path=str(out),files=len(meta['hashes']),result_available=meta['result_available'])))
if __name__=='__main__':main()
