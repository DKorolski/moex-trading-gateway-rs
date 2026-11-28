"""Read-only separate passive-telemetry export, after observer inactive/no-job.
Original source public collector remains unchanged. No AOF/private input bytes.
"""
import hashlib,io,json,os,stat,subprocess,sys,tarfile
from pathlib import Path
import common as c
from resource_observer import observer_unit
def main():
    c.need(c.B==c.INSTALL and os.geteuid()==0,'ROOT_INSTALLED_COLLECTOR_ONLY')
    raw=c.cmd('systemctl','show',observer_unit(c.RUN),'-p','MainPID','-p','ControlPID','-p','Job','-p','ActiveState').stdout
    state=c.fields(raw);c.need(state['MainPID']==state['ControlPID']=='0' and state['Job'] in ('','0') and state['ActiveState'] in ('inactive','failed'),'OBSERVER_NOT_CLOSED')
    files={}
    for n in ['samples.jsonl','summary.json','arming.json']:
        p=c.DATA/'telemetry'/n
        if not p.exists() and not p.is_symlink():continue
        p=c.protected(p)
        before=p.lstat();c.need(stat.S_ISREG(before.st_mode) and before.st_uid==0 and before.st_nlink==1 and before.st_size<=16*1024*1024,'TELEMETRY_FILE_BOUND')
        body=p.read_bytes();after=p.stat();c.need((before.st_ino,before.st_size,before.st_mtime_ns)==(after.st_ino,after.st_size,after.st_mtime_ns),'TELEMETRY_CHANGED')
        files[n]=body
    files['COLLECTION.json']=c.enc(dict(schema='finam.md.passive-resource-collection.v1',run_id=c.RUN,state=state,
        hashes={n:hashlib.sha256(b).hexdigest() for n,b in files.items()},provider_calls=0,private_inputs=False,aof_contents=False))
    with tarfile.open(fileobj=sys.stdout.buffer,mode='w|gz') as t:
        for n,b in sorted(files.items()):
            m=tarfile.TarInfo(n);m.mode=0o644;m.size=len(b);t.addfile(m,io.BytesIO(b))
if __name__=='__main__':main()
