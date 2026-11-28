"""MD-only procedure primitives. Imports do not access provider/systemd."""
import datetime as dt, hashlib, json, os, re, stat, subprocess, time
from pathlib import Path

B=Path(__file__).resolve().parent
RUN=json.loads((B/'contract.json').read_bytes())['run_id']
if not isinstance(RUN,str) or re.fullmatch(r'md-gateway-[a-z0-9-]{1,64}',RUN) is None:
    raise ValueError('SAFE_RUN_NAMESPACE_REQUIRED')
INSTALL=Path('/opt/finam-md-gateway')/RUN
DATA=Path('/var/lib/finam-md-gateway')/RUN
TMP=Path('/run/finam-md-gateway')/RUN
APPROVAL=Path('/etc/finam-md-gateway/approvals')/(RUN+'.json')
SECRET=Path('/etc/moex-signal-shadow/credentials/finam-read-only-secret')
BINDING=Path('/etc/moex-signal-shadow/approvals/candle-session-20261102-0700-account.private.json')
COMMIT='bb6ccc96690e09d50897a2a55ccd4b36feaece3d'
ELF='4f02d2ebdfcb5c86190af1e445dbc26017d1727f48d54d06f1ae310b886906e6'
PORT=17379
ENV=dict(PATH='/usr/sbin:/usr/bin:/sbin:/bin',LANG='C.UTF-8',LC_ALL='C.UTF-8',TZ='UTC',PYTHONDONTWRITEBYTECODE='1')
class Hold(Exception):pass
def need(ok,code):
    if not ok:raise Hold(code)
def sha(b):return hashlib.sha256(b).hexdigest()
def enc(v):return json.dumps(v,sort_keys=True,separators=(',',':'),allow_nan=False).encode()
def decode(b):
    def pairs(items):
        out={}
        for k,v in items:need(k not in out,'DUPLICATE_JSON');out[k]=v
        return out
    return json.loads(b,object_pairs_hook=pairs,parse_constant=lambda _:(_ for _ in ()).throw(Hold('NONFINITE_JSON')))
def load(p):return decode(Path(p).read_bytes())
def now():return time.time_ns()//1000000
def ms(s):
    need(isinstance(s,str) and re.fullmatch(r'\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2})',s) is not None,'RFC3339_REQUIRED')
    # Preserve original evidence bytes. Python3.9 needs nanoseconds truncated
    # only in the parsed view, and float timestamps can lose a millisecond.
    parsed=re.sub(r'(\.\d{6})\d+(?=Z$|[+-]\d{2}:\d{2}$)',r'\1',s)
    d=dt.datetime.fromisoformat(parsed.replace('Z','+00:00'));need(d.tzinfo is not None,'TIMEZONE_REQUIRED')
    delta=d-dt.datetime(1970,1,1,tzinfo=dt.timezone.utc)
    return (delta.days*86400+delta.seconds)*1000+delta.microseconds//1000
def rfc(n):return dt.datetime.fromtimestamp(n/1000,dt.timezone.utc).isoformat(timespec='seconds').replace('+00:00','Z')
def protected(p,owners=(0,)):
    p=Path(p).absolute()
    for a in [p,*p.parents]:
        s=a.lstat();need(not stat.S_ISLNK(s.st_mode) and s.st_uid in owners and not s.st_mode&0o022,'PROTECTED_PATH')
    return p
def trusted(p):
    p=protected(p);s=p.stat()
    need(stat.S_ISREG(s.st_mode) and s.st_nlink==1 and s.st_gid==0 and stat.S_IMODE(s.st_mode)==0o600 and s.st_size<=16384,'PRIVATE_FILE')
    return p.read_bytes()
def save(p,v,mode=0o600,uid=0,gid=0):
    p=Path(p);protected(p.parent)
    fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,mode)
    os.fchmod(fd,mode);os.fchown(fd,uid,gid)
    with os.fdopen(fd,'wb') as f:f.write(v if isinstance(v,bytes) else enc(v));f.flush();os.fsync(f.fileno())
    fd=os.open(p.parent,os.O_RDONLY|os.O_DIRECTORY)
    try:os.fsync(fd)
    finally:os.close(fd)
def mkdir(p,mode=0o755,uid=0,gid=0,existing=False):
    p=Path(p)
    if p.exists():need(existing and p.is_dir(),'NEW_DIRECTORY_REQUIRED');protected(p);return
    protected(p.parent);p.mkdir(mode=0o700);os.chown(p,uid,gid);p.chmod(mode)
class Budget:
    def __init__(self,end):self.end=end
    def left(self):
        left=self.end-time.monotonic();need(left>.005,'ABSOLUTE_BUDGET_EXHAUSTED');return left
def cmd(*a,timeout=20,allowed=(0,),budget=None):
    if budget is not None:timeout=min(timeout,budget.left())
    try:p=subprocess.run(list(map(str,a)),capture_output=True,timeout=timeout,env=ENV)
    except (OSError,subprocess.TimeoutExpired):raise Hold('COMMAND_UNAVAILABLE_OR_TIMEOUT') from None
    need(p.returncode in allowed,'COMMAND_REFUSED');return p
def fields(raw):return dict(l.split('=',1) for l in raw.decode().splitlines() if '=' in l)
def unit(role):
    need(role in ('md','redis','prepare','stop','emergency','finish'),'OWN_UNIT_ROLE')
    return 'finam-'+RUN+'-'+role+'.service'
def state(role,budget=None):
    props=['LoadState','FragmentPath','DropInPaths','ActiveState','MainPID','ControlPID','ExecMainPID',
        'ExecMainCode','ExecMainStatus','ExecMainStartTimestampMonotonic','ExecMainExitTimestampMonotonic',
        'InvocationID','ControlGroup','Result','User','Group','Job']
    value=fields(cmd('systemctl','show',unit(role),*[v for p in props for v in ['-p',p]],timeout=.5 if budget else 20,budget=budget).stdout)
    need(set(props)<=set(value),'MANAGER_FIELDS_INCOMPLETE');return value
def job_id(s):
    need('Job' in s,'MANAGER_JOB_UNKNOWN')
    value=s['Job']
    if value=='':return 0 # systemctl 255 formats the no-job tuple as empty
    m=re.fullmatch(r'(\d+)(?:\s+/org/freedesktop/systemd1/job/\d+)?',value)
    need(m is not None,'MANAGER_JOB_UNKNOWN');return int(m.group(1))
def populated(role,s):
    group=s.get('ControlGroup') or '/system.slice/'+unit(role)
    need(group=='/system.slice/'+unit(role),'OWN_CGROUP_ONLY')
    p=Path('/sys/fs/cgroup')/group.lstrip('/')/'cgroup.events'
    if not p.exists():return False
    rows=dict(l.split() for l in p.read_text().splitlines());need(rows.get('populated') in ('0','1'),'CGROUP_EVENTS')
    return rows['populated']=='1'
def terminal(role,s):
    return job_id(s)==0 and s.get('ActiveState') in ('inactive','failed') and s['MainPID']==s['ControlPID']=='0' and not populated(role,s)
def boot():return Path('/proc/sys/kernel/random/boot_id').read_text().strip()
def start_fence(role,t):
    need(t['boot_id']==boot(),'START_BOOT_CHANGED')
    at=now();mono=time.monotonic_ns()//1000000
    need(abs(at-mono-t['wall_mono_offset_ms'])<=100,'START_CLOCK_MAPPING_CHANGED')
    lo=t['start_ms'] if role=='md' else t['prepare_ms']
    hi=t['start_before_ms'] if role=='md' else t['start_ms']
    need(lo<=at<hi and lo-t['wall_mono_offset_ms']<=mono<hi-t['wall_mono_offset_ms'],'START_WINDOW_MISSED')
    return min((hi-at)/1000,(hi-t['wall_mono_offset_ms']-mono)/1000)
def timing(c,at):
    date_admission(c,at)
    # Geometry only. Runtime arm calls this AFTER readiness + input validation.
    start=((at+120000+59999)//60000)*60000
    need(start<=ms(c['start_corridor_end']),'START_CORRIDOR_MISSED')
    duration=c['duration_seconds']*1000;end=start+duration
    return dict(run_id=RUN,start_ms=start,prepare_ms=start-60000,start_before_ms=start+60000,
        duration_seconds=c['duration_seconds'],normal_stop_ms=end-30000,redis_stop_ms=end-15000,
        emergency_ms=end-5000,hard_deadline_ms=end,
        boot_id=Path('/proc/sys/kernel/random/boot_id').read_text().strip() if Path('/proc/sys/kernel/random/boot_id').exists() else 'OFFLINE',
        wall_mono_offset_ms=at-time.monotonic_ns()//1000000,created_at_ms=at)
def date_admission(c,at):
    need(c.get('execution_dates_configured') is True and c.get('template_only') is False,'EXACT_WINDOW_NOT_CONFIGURED')
    need(ms(c['start_corridor_begin'])<=at<=ms(c['start_corridor_end'])-120000,'EXACT_DATE_OR_READY_WINDOW_MISSED')
def authority(execution=False):
    from verify_package import verify_directory
    need(os.geteuid()==0,'ROOT_REQUIRED');protected(B)
    for p in B.rglob('*'):
        protected(p)
        if p.is_file():need(p.stat().st_nlink==1,'PACKAGE_HARDLINK_REFUSED')
    pin=verify_directory(B)['manifest_sha256']
    a=decode(trusted(APPROVAL));need(a['run_id']==RUN and a['manifest_sha256']==pin and a['execution_review_accepted'] is True
        and a['operator_installation_authorized'] is True,'EXTERNAL_INSTALL_APPROVAL')
    if execution:need(a['operator_execution_authorized'] is True,'EXTERNAL_EXECUTION_APPROVAL')
    return pin
def protected_state():return decode(cmd('/usr/bin/python3','-B',B/'protected_probe.py',timeout=90).stdout)
def same_protected():need(protected_state()==load(B/'reference/protected-baseline.json'),'PROTECTED_STATE_DRIFT')
def contract():
    c=load(B/'contract.json')
    need(c['run_id']==RUN and c['source_commit']==COMMIT and c['elf_sha256']==ELF and c['redis_port']==PORT,'EXACT_CONTRACT')
    need(re.fullmatch(r'md-gateway-[a-z0-9-]{1,64}',RUN) is not None,'SAFE_RUN_NAMESPACE')
    need(c['schema']=='finam.md.overnight-contract.v1' and c['profile']=='md_overnight_v1','OVERNIGHT_PROFILE')
    need(type(c['duration_seconds']) is int and 7200<=c['duration_seconds']<=86400
        and c['hard_deadline_offset_seconds']==c['duration_seconds'] and c['maximum_attempts']==1
        and c['instruments']==['imoexf','usdrubf','riz6'],'FIXED_MD_PROFILE')
    need(c['start_policy']=='ready_then_freeze_overnight_v1' and c['nominal_start_delay_seconds']==120
        and c['readiness_max_age_ms']==300000 and c['start_grace_seconds']==60,'EXACT_READY_PROFILE')
    need(c['normal_stop_before_deadline_seconds']==30 and c['redis_stop_before_deadline_seconds']==15
        and c['emergency_before_deadline_seconds']==5 and c['prepare_offset_seconds']==-60,'FIXED_STOP_GEOMETRY')
    need(c['minimum_next_open_observation_seconds'] in (3600,7200),'POST_OPEN_WINDOW')
    need(c['snapshot_page_rows']==16 and c['snapshot_row_caps']==dict(m1=4096,m10=512,sessions=8)
        and c['snapshot_max_bytes']==256*1024*1024 and c['snapshot_budget_seconds']==12
        and c['snapshot_mode']=='paged_stable_after_md_exit','BOUNDED_PAGED_SNAPSHOT')
    need(c['readonly'] is True and c['redis_db']==15 and c['redis_maxmemory_bytes']==128*1024*1024,'DATA_SOURCE_PROFILE')
    configured=c.get('execution_dates_configured')
    need(type(configured) is bool and c['template_only'] is (not configured),'TEMPLATE_AUTHORITY')
    if configured:
        begin,end=ms(c['start_corridor_begin']),ms(c['start_corridor_end'])
        need(120000<=end-begin<=86400000 and (begin+10800000)//86400000==(end+10800000)//86400000,'EXACT_START_DATE_CORRIDOR')
    else:need(c['start_corridor_begin'] is None and c['start_corridor_end'] is None,'TEMPLATE_WINDOW')
    need(all(c[k] is False for k in ['orders','models','db0','retry','rollover','adopt_previous']),'CLOSED_SURFACES')
    need(c['exit_witness_profile']=='root_exec_stop_post_v1','EXIT_WITNESS_PROFILE')
    return c
