"""Bounded passive telemetry, never auth/provider/signal/model/Redis commands.
Own root700 telemetry directory only; no reads of private inputs or AOF contents.
This observer does NOT supply source readiness, STOP proofs or market credit.
"""
import json,os,re,shutil,stat,subprocess,time
from pathlib import Path
INTERVAL=120;TAIL=125;MAX_BYTES=16*1024*1024
def safe_run(run):assert re.fullmatch(r'md-gateway-[a-z0-9-]{1,64}',run)
def observer_unit(run):safe_run(run);return 'finam-'+run+'-observe.service'
def unit_body(run,install,data,duration):
    safe_run(run);assert 7200<=duration<=86400
    return f'''[Unit]
Description=Passive bounded MD resource evidence; no provider or safety actions
ConditionPathExists={data}/timing.json
[Service]
Type=exec
User=root
Restart=no
NoNewPrivileges=yes
CapabilityBoundingSet=
AmbientCapabilities=
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
UMask=0077
RestrictAddressFamilies=AF_UNIX
ReadWritePaths={data}/telemetry
ExecStart=/usr/bin/python3 -B {install}/resource_observer.py
RuntimeMaxSec={duration+600}s
MemoryMax=64M
CPUQuota=10%
TasksMax=16
KillMode=control-group
TimeoutStopSec=3s
Environment=TZ=UTC PYTHONDONTWRITEBYTECODE=1
'''
def aof_size(root,limit=256):
    """Metadata only. scandir raises denied access instead of rglob's false0."""
    total=0;count=0;pending=[Path(root)]
    try:
        st=Path(root).lstat()
        if not stat.S_ISDIR(st.st_mode) or stat.S_ISLNK(st.st_mode):return None,False
        while pending:
            with os.scandir(pending.pop()) as entries:
                for item in entries:
                    count+=1
                    if count>limit:return None,False
                    st=item.stat(follow_symlinks=False)
                    if stat.S_ISDIR(st.st_mode):pending.append(Path(item.path))
                    elif stat.S_ISREG(st.st_mode) and st.st_nlink==1:total+=st.st_size
                    else:return None,False
        return total,True
    except OSError:return None,False
def sample(run,data,cgroups=Path('/sys/fs/cgroup/system.slice'),meminfo=Path('/proc/meminfo')):
    safe_run(run);data=Path(data);metrics={}
    for role in ['md','redis','stop','finish']:
        root=Path(cgroups)/('finam-'+run+'-'+role+'.service');row={}
        for name in ['memory.current','memory.peak','cpu.stat','pids.current','cgroup.events']:
            try:row[name]=(root/name).read_text()[:4096].strip()
            except FileNotFoundError:row[name]=None
        metrics[role]=row
    logs={}
    for name in ['gateway.jsonl','redis.log']:
        p=data/name
        try:
            st=p.lstat();assert stat.S_ISREG(st.st_mode) and not p.is_symlink();logs[name]=st.st_size
        except FileNotFoundError:logs[name]=None
    aof,bounded=aof_size(data/'redis')
    memory={r.split(':')[0]:int(r.split()[1])*1024 for r in Path(meminfo).read_text().splitlines() if r.startswith(('MemAvailable:','MemTotal:'))}
    return dict(schema='finam.md.passive-resource-sample.v1',run_id=run,at_ms=time.time_ns()//1000000,
        mono_us=time.monotonic_ns()//1000,cgroups=metrics,log_bytes=logs,aof_disk_bytes=aof,aof_scan_complete=bounded,
        disk_free_bytes=shutil.disk_usage(data).free,memory=memory,
        near_public_log_cap=any(v is not None and v>=48*1024*1024 for v in logs.values()),
        policy='OBSERVE_ONLY_NO_AUTOMATIC_STOP_OR_ADMISSION')
def main():
    import common as c
    c.need(c.B==c.INSTALL and os.geteuid()==0,'ROOT_INSTALLED_OBSERVER_ONLY')
    t=c.load(c.DATA/'timing.json');c.need(t['run_id']==c.RUN and t['boot_id']==c.boot(),'OBSERVER_RUN_BOOT')
    root=c.DATA/'telemetry';c.protected(root);path=root/'samples.jsonl'
    end=(t['hard_deadline_ms']-t['wall_mono_offset_ms'])/1000+TAIL
    c.need(time.monotonic()<end,'OBSERVER_WINDOW_EXPIRED')
    fd=os.open(path,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600);count=0;errors=0;written=0
    with os.fdopen(fd,'wb') as f:
        while time.monotonic()<end:
            try:
                row=sample(c.RUN,c.DATA)
                reply=subprocess.run(['timedatectl','show','-p','NTPSynchronized'],capture_output=True,timeout=3)
                row['ntp_synchronized']=reply.returncode==0 and reply.stdout.strip()==b'NTPSynchronized=yes'
                row['wall_mono_drift_ms']=row['at_ms']-row['mono_us']//1000-t['wall_mono_offset_ms']
            except Exception as e:
                errors+=1;row=dict(schema='finam.md.passive-resource-error.v1',run_id=c.RUN,at_ms=c.now(),error=type(e).__name__)
            raw=c.enc(row)+b'\n';written+=len(raw);c.need(written<=MAX_BYTES,'OBSERVER_FILE_BOUND')
            f.write(raw);f.flush();os.fsync(f.fileno());count+=1
            time.sleep(max(0,min(INTERVAL,end-time.monotonic())))
        f.flush();os.fsync(f.fileno())
    c.save(root/'summary.json',dict(schema='finam.md.passive-resource-result.v1',run_id=c.RUN,samples=count,errors=errors,
        bytes=written,closed_at_ms=c.now(),source_of_readiness=False,source_of_safety_proof=False,
        interval_seconds=INTERVAL,observer_tail_seconds=TAIL,read_only_to_contours=True,provider_calls=0))
if __name__=='__main__':main()
