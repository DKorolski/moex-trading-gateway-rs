"""LOCAL Linux CLI regression only. No systemd/provider/keys/host writes.
Setup inside disposable container, then re-exec UID0 cap_eff/bnd=0 + NNP1.
"""
import importlib.util,json,os,stat,subprocess,sys
from pathlib import Path
ROOT=Path('/run/aof-cap0-regression')
def child(baseline):
    import resource_observer as candidate
    status=dict(line.split(':',1) for line in Path('/proc/self/status').read_text().splitlines() if ':' in line)
    caps={k:int(status[k],16) for k in ['CapEff','CapPrm','CapInh','CapAmb','CapBnd']}
    assert os.geteuid()==0 and not any(caps.values()) and int(status['NoNewPrivs'])==1
    spec=importlib.util.spec_from_file_location('immutable_r0_observer',baseline);old=importlib.util.module_from_spec(spec);spec.loader.exec_module(old)
    data=ROOT/'data';denied=False
    try:
        with os.scandir(data/'redis') as values:list(values)
    except PermissionError:denied=True
    assert denied
    before=old.sample('md-gateway-cap0-fixture',data,ROOT/'no-cgroups',ROOT/'meminfo')
    after=candidate.sample('md-gateway-cap0-fixture',data,ROOT/'no-cgroups',ROOT/'meminfo')
    assert (before['aof_disk_bytes'],before['aof_scan_complete'])==(0,True)
    assert (after['aof_disk_bytes'],after['aof_scan_complete'])==(None,False)
    assert after['log_bytes']==before['log_bytes'] and after['memory']==before['memory']
    assert candidate.aof_size(ROOT/'empty')==(0,True)
    assert candidate.aof_size(ROOT/'readable')==(17,True)
    assert candidate.aof_size(ROOT/'partial')==(None,False)
    print(json.dumps(dict(status='PASS_LOCAL_LINUX_UID0_CAP0_AOF_REGRESSION',uid=0,caps=caps,nnp=1,
        redis_owner=dict(uid=103,gid=106,mode='0700'),dummy_file_bytes=17,permission_error_observed=denied,
        baseline=dict(aof_disk_bytes=0,aof_scan_complete=True),candidate=dict(aof_disk_bytes=None,aof_scan_complete=False),
        readable_empty=dict(aof_disk_bytes=0,aof_scan_complete=True),readable_17_bytes=True,nested_partial_unknown=True,
        other_metrics_preserved=True,provider_calls=0,real_credentials=False,native_systemd=False,vps=False)))
def setup(baseline):
    assert os.geteuid()==0;ROOT.mkdir(mode=0o755);(ROOT/'data').mkdir(mode=0o755)
    redis=ROOT/'data/redis';redis.mkdir(mode=0o700);file=redis/'dummy.aof';file.write_bytes(b'12345678901234567');file.chmod(0o600)
    os.chown(file,103,106);os.chown(redis,103,106)
    (ROOT/'data/gateway.jsonl').write_bytes(b'PUBLIC_LOG');(ROOT/'meminfo').write_text('MemTotal: 1000 kB\nMemAvailable: 800 kB\n')
    (ROOT/'empty').mkdir(mode=0o700);(ROOT/'readable').mkdir(mode=0o700);(ROOT/'readable/part').write_bytes(b'12345678901234567')
    (ROOT/'partial').mkdir(mode=0o700);(ROOT/'partial/public').write_bytes(b'123')
    private=ROOT/'partial/private';private.mkdir(mode=0o700);os.chown(private,103,106)
    result=subprocess.run(['setpriv','--bounding-set=-all','--inh-caps=-all','--ambient-caps=-all','--no-new-privs',
        sys.executable,'-B',str(Path(__file__).resolve()),'--child',baseline],timeout=20)
    raise SystemExit(result.returncode)
if __name__=='__main__':
    if sys.argv[1]=='--child':child(sys.argv[2])
    else:setup(sys.argv[1])
