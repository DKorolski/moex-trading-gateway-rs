"""One bounded host procedure. No action occurs on import; exact own resources only."""
import grp, platform, pwd, secrets, shutil
from common import *
from units import controllers, services, verify_guards
def require_official_calendar(c,at):
    from official_calendar import require_allowed
    return require_allowed(c,at,B)

def host(c):
    need(platform.system()=='Linux' and platform.machine()=='x86_64' and Path('/sys/fs/cgroup/cgroup.controllers').is_file(),'HOST_ABI')
    need(tuple(map(int,platform.libc_ver()[1].split('.')[:2]))>=(2,34),'GLIBC')
    u=pwd.getpwnam('moex-signal-shadow');g=grp.getgrnam('moex-signal-shadow');ru=pwd.getpwnam('redis')
    need((u.pw_uid,u.pw_gid,g.gr_gid)==(999,996,996) and (ru.pw_uid,ru.pw_gid)==(c['redis_uid'],c['redis_gid']),'EXISTING_USERS_ONLY')
    need(sha(Path('/usr/bin/redis-server').read_bytes())==c['redis_binary_sha256'],'REDIS_DEPENDENCY_PIN')
    need(shutil.disk_usage('/var/lib').free>=2*1024**3,'DISK_HEADROOM')
    mem={l.split(':')[0]:int(l.split()[1])*1024 for l in Path('/proc/meminfo').read_text().splitlines() if l.startswith('MemAvailable:')}
    need(mem['MemAvailable']>=1536*1024**2,'MEMORY_HEADROOM')
    need('NTPSynchronized=yes' in cmd('timedatectl','show','-p','NTPSynchronized').stdout.decode(),'NTP_UNSYNCHRONIZED')
    need(cmd('findmnt','-n','-o','FSTYPE','--target','/run').stdout.strip()==b'tmpfs','PRIVATE_RUNTIME_TMPFS')
    need(sha((B/'bin/finam-md-gateway').read_bytes())==ELF,'PRODUCTION_ELF_PIN')
    need(b'not found' not in cmd('ldd',B/'bin/finam-md-gateway').stdout,'ABI_LINKAGE')
    return ru
def clock():
    value=decode(cmd('/usr/bin/python3','-B',B/'clock_probe.py',timeout=15).stdout)
    need(value['status']=='PASS' and value['clock_uncertainty_estimate_ms']<=100,'CLOCK_BOUND')
    return value
def verify_own(role,budget=None):
    policy=load(DATA/'stop-policy.json');s=state(role,budget)
    need(s['FragmentPath']==str(Path('/etc/systemd/system')/unit(role)) and s['DropInPaths']=='','OWN_UNIT_FILE')
    need(sha(protected(Path(s['FragmentPath'])).read_bytes())==policy['unit_sha256'][role],'OWN_UNIT_BYTES')
    need(s['User']==('moex-signal-shadow' if role=='md' else 'redis'),'OWN_UNIT_USER')
    intent=load(DATA/('intent-'+role+'.json')) if (DATA/('intent-'+role+'.json')).exists() else None
    if intent is None:
        need(terminal(role,s) and int(s['ExecMainPID'])==0,'UNOWNED_INVOCATION')
        return s
    need(intent['boot_id']==boot() and intent['unit_sha256']==policy['unit_sha256'][role],'BOOT_OR_INTENT_CHANGED')
    pending=job_id(s)
    if pending and (s['ActiveState']=='activating' or int(s['ExecMainPID'])==0):
        path=DATA/('job-'+role+'.json')
        if path.exists():need(load(path)['job_id']==pending,'REPLACED_START_JOB')
        else:save(path,dict(job_id=pending,boot_id=intent['boot_id'],unit=unit(role),attribution='fresh_unit_single_root_start_intent',intent_id=intent['intent_id']))
    if int(s['ExecMainPID'])!=0:
        started=int(s['ExecMainStartTimestampMonotonic'])
        # Attribution is NOT eligibility. A late but exact own invocation must
        # remain containable. Qualification checks the upper fence separately.
        need(intent['requested_mono_us']<=started<=time.monotonic_ns()//1000,'INVOCATION_BEFORE_OWN_INTENT')
        bound=DATA/('owner-'+role+'.json')
        value={k:s[k] for k in ['InvocationID','ExecMainPID','ExecMainStartTimestampMonotonic']}
        need(len(s['InvocationID'])==32 and int(s['InvocationID'],16)>0,'INVOCATION_ID')
        if bound.exists():need(load(bound)==value,'REPLACED_INVOCATION')
        else:save(bound,value)
    return s
def revoke(role):
    path=TMP/('permit-'+role+'.json')
    if path.exists():path.unlink()
def start_own(role,t):
    left=start_fence(role,t);budget=Budget(time.monotonic()+left)
    s=verify_own(role,budget);need(terminal(role,s) and s['ExecMainPID']=='0','FRESH_UNIT_ONLY')
    start_fence(role,t)
    policy=load(DATA/'stop-policy.json')
    intent=dict(boot_id=t['boot_id'],requested_mono_us=time.monotonic_ns()//1000,unit=unit(role),
        unit_sha256=policy['unit_sha256'][role],intent_id=secrets.token_hex(16),timing=t)
    save(DATA/('intent-'+role+'.json'),intent)
    start_fence(role,t)
    save(TMP/('permit-'+role+'.json'),intent,0o644)
    try:
        # Last caller fence after every slow check AND durable intent write.
        left=start_fence(role,t)
        raw=cmd('busctl','call','org.freedesktop.systemd1','/org/freedesktop/systemd1',
            'org.freedesktop.systemd1.Manager','StartUnit','ss',unit(role),'fail',timeout=min(2,left),budget=budget).stdout
        import shlex
        words=shlex.split(raw.decode());need(len(words)==2 and words[0]=='o','START_JOB_REPLY')
        m=re.fullmatch(r'/org/freedesktop/systemd1/job/(\d+)',words[1]);need(m is not None,'START_JOB_PATH')
        save(DATA/('job-'+role+'.json'),dict(job_id=int(m.group(1)),boot_id=t['boot_id'],unit=unit(role),intent_id=intent['intent_id'],attribution='StartUnit_reply'))
        expected=ELF if role=='md' else contract()['redis_binary_sha256']
        while True:
            start_fence(role,t);s=verify_own(role,budget)
            if int(s['MainPID'])>0:
                proc=Path('/proc')/s['MainPID']
                if sha((proc/'exe').read_bytes())==expected:break
            need(s['ActiveState'] not in ('failed','inactive'),'SERVICE_GATE_REFUSED_OR_EXITED')
            time.sleep(min(.02,budget.left()))
        start_fence(role,t)
        if role=='md':
            v=dict(l.split(':',1) for l in (proc/'status').read_text().splitlines())
            need([int(x) for x in v['Uid'].split()]==[999]*4,'PROCESS_UID')
            need(all(int(v[k].strip(),16)==0 for k in ['CapEff','CapPrm','CapInh','CapAmb']),'PROCESS_CAPABILITIES')
        start_fence(role,t)
        save(DATA/('start-'+role+'.json'),dict(state=s,at_ms=now(),mono_us=time.monotonic_ns()//1000,qualification_eligible=True,intent_id=intent['intent_id']))
    except Exception:
        revoke(role)
        from containment import record
        record(DATA/('start-uncertain-'+role+'.json'),dict(status='UNQUALIFIED_START_ATTEMPT',intent_id=intent['intent_id']),time.monotonic()+.2)
        raise
    finally:revoke(role)
def install():
    c=contract();require_official_calendar(c,now())
    pin=authority();need(B!=INSTALL,'STAGING_INSTALL_ONLY');date_admission(c,now());host(c);same_protected()
    for p in [INSTALL,DATA,TMP]:need(not p.exists(),'NEW_PATH_REQUIRED')
    need(not list(Path('/etc/systemd/system').glob('finam-'+RUN+'-*')),'NEW_UNITS_REQUIRED')
    for p in [INSTALL.parent,DATA.parent,TMP.parent]:mkdir(p,existing=True)
    # Only verified public package files are copied, without generated caches.
    from verify_package import verify_directory
    verify_directory(B);mkdir(INSTALL)
    for src in sorted(B.rglob('*')):
        if src.is_dir():continue
        dst=INSTALL/src.relative_to(B)
        for parent in reversed(list(dst.parent.relative_to(INSTALL).parents)):
            if str(parent)!='.':mkdir(INSTALL/parent,existing=True)
        mkdir(dst.parent,existing=True)
        save(dst,src.read_bytes(),src.stat().st_mode&0o777)
    mkdir(DATA,0o711);mkdir(DATA/'redis',0o700,c['redis_uid'],c['redis_gid']);mkdir(DATA/'exit',0o700)
    save(DATA/'gateway.jsonl',b'');save(DATA/'redis.log',b'')
    for n,b in services().items():save(Path('/etc/systemd/system')/n,b.encode(),0o644)
    cmd('systemctl','daemon-reload');same_protected()
    save(DATA/'installation.json',dict(status='INSTALLED_NOT_ARMED_NOT_RUNNING',manifest_sha256=pin,at_ms=now()))
    print('INSTALLED_NOT_ARMED_NOT_RUNNING')
def prepare_inputs(c):
    # All slow provider/host/clock work finishes before T/H are frozen.
    host(c);same_protected()
    clock_value=clock();save(DATA/'clock-before.json',clock_value)
    raw=trusted(BINDING);binding=decode(raw)
    need(sha(raw)==c['binding_sha256'] and sha(binding['account_id'].encode())==c['selected_account_sha256']
        and binding['read_only_credentials'] is True,'EXACT_READONLY_ACCOUNT')
    auth=decode(cmd('/usr/bin/python3','-B',B/'auth_calendar.py',timeout=45).stdout)
    need(auth['binding_sha256']==c['binding_sha256'] and auth['auth']['readonly'] is True
        and auth['auth']['selected_account_sha256']==c['selected_account_sha256'],'FRESH_AUTH_BINDING')
    save(DATA/'auth-calendar-before.json',auth)
    mkdir(TMP,0o711);secret=trusted(SECRET);need(secret.strip() and not any(chr(x).isspace() for x in secret.strip()),'SECRET_FORMAT')
    save(TMP/'readonly-secret',secret,0o600,999,996)
    writer=secrets.token_hex(32);reader=secrets.token_hex(32)
    save(TMP/'control.private.json',dict(reader=reader))
    prefix='finam_md_v1:'+RUN+':*'
    acl=f'user default off\nuser md_writer on #{sha(writer.encode())} ~{prefix} -@all +auth +hello +select +ping +client|setname +client|id +evalsha +script|load +type +xrange +xrevrange +xadd +get +set +multi +exec +discard\n'
    acl+=f'user md_reader on #{sha(reader.encode())} ~{prefix} -@all +auth +hello +select +ping +type +xrange +xrevrange +xlen +get +info\n'
    save(TMP/'redis.acl',acl.encode(),0o600,c['redis_uid'],c['redis_gid'])
    redis=f'bind 127.0.0.1\nport {PORT}\nprotected-mode yes\ndaemonize no\nsupervised no\ndatabases 16\ndir {DATA}/redis\npidfile {DATA}/redis/redis.pid\nlogfile ""\nsave ""\nappendonly yes\nappendfsync always\nno-appendfsync-on-rewrite no\nauto-aof-rewrite-percentage 0\nmaxmemory 128mb\nmaxmemory-policy noeviction\naclfile {TMP}/redis.acl\n'
    save(TMP/'redis.conf',redis.encode(),0o644)
    config=dict(schema_version=1,run_id=RUN,account_id=binding['account_id'],secret_file=str(TMP/'readonly-secret'),
        redis_url=f'redis://md_writer:{writer}@127.0.0.1:{PORT}/15',instruments=c['instruments'],run_for_seconds=c['duration_seconds'],bootstrap_minutes=30,m10=True)
    save(TMP/'gateway.private.json',enc(config),0o600,999,996)
    save(DATA/'private-input-hashes.json',dict(config_sha256=sha(enc(config)),acl_sha256=sha(acl.encode()),finam_access_tokens_saved=False))
    # Refuse a port taken since proposal; never use or reconfigure that listener.
    listeners=cmd('ss','-H','-ltn').stdout.decode().splitlines()
    need(not any(l.split()[3].rsplit(':',1)[-1]==str(PORT) for l in listeners),'PORT_IN_USE')
    check=cmd('runuser','-u','moex-signal-shadow','--',INSTALL/'bin/finam-md-gateway','check-config',TMP/'gateway.private.json')
    need(decode(check.stdout)['status']=='CONFIG_VALID_NOT_ADMITTED','PRODUCTION_CONFIG_VALIDATION')
    save(DATA/'config-validation.json',decode(check.stdout))
    same_protected()
    receipt=dict(schema='finam.md.ready-receipt.v1',run_id=RUN,boot_id=boot(),completed_at_ms=now(),
        readonly=auth['auth']['readonly'],selected_account_sha256=auth['auth']['selected_account_sha256'],
        binding_sha256=auth['binding_sha256'],auth_expires_at_ms=ms(auth['auth']['actual_expires_at']),
        clock_uncertainty_ms=clock_value['clock_uncertainty_estimate_ms'],inputs_validated=True,protected_equal=True,
        input_sha256={n:sha((TMP/n).read_bytes()) for n in ['gateway.private.json','redis.conf','redis.acl']})
    return receipt,auth

def arm():
    from readiness import phase_plan,validate_ready
    need(B==INSTALL,'INSTALLED_PATH_REQUIRED');c=contract();require_official_calendar(c,now())
    pin=authority(True);date_admission(c,now())
    need(load(DATA/'installation.json')['manifest_sha256']==pin,'INSTALLATION_PIN')
    need(not (DATA/'timing.json').exists() and not TMP.exists(),'NO_REARM_OR_ADOPTION')
    save(DATA/'arm-attempt.json',dict(run_id=RUN,at_ms=now(),maximum_attempts=1))
    for role in ['md','redis']:
        s=state(role);need(terminal(role,s) and s['ExecMainPID']=='0','NEVER_STARTED_UNITS')
    ready,auth=prepare_inputs(c)
    t=timing(c,now())
    coverage=phase_plan(auth,t,c);validate_ready(c,ready,t,now())
    save(DATA/'ready.json',ready);save(DATA/'trading-window.json',coverage)
    save(DATA/'timing.json',t)
    save(DATA/'stop-policy.json',dict(run_id=RUN,manifest_sha256=pin,timing=t,ready_sha256=sha(enc(ready)),
        unit_sha256={r:sha(b.encode()) for r,b in [('md',services()[unit('md')]),('redis',services()[unit('redis')])]}))
    for n,b in controllers(t).items():save(Path('/etc/systemd/system')/n,b.encode(),0o644)
    cmd('systemctl','daemon-reload')
    for role in ['stop','emergency','finish']:cmd('systemctl','enable','--now',unit(role)[:-8]+'.timer')
    guards=verify_guards(t,Budget(time.monotonic()+10))
    from readiness import check_local_ready
    check_local_ready(c,t,now())
    need(now()<t['prepare_ms'],'GUARD_SETUP_MISSED_PREPARATION')
    cmd('systemctl','enable','--now',unit('prepare')[:-8]+'.timer')
    save(DATA/'arming.json',dict(status='READY_ONE_CHAIN_ARMED',timing=t,guards=guards,at_ms=now()))
    print(enc(dict(status='READY_ONE_CHAIN_ARMED_NOT_STARTED',start=rfc(t['start_ms']),
        stop=rfc(t['normal_stop_ms']),deadline=rfc(t['hard_deadline_ms']))).decode())

def prepare():
    from readiness import check_local_ready
    need(B==INSTALL,'INSTALLED_PATH_REQUIRED');c=contract();require_official_calendar(c,now())
    authority(True);t=load(DATA/'timing.json')
    need(t['prepare_ms']<=now()<t['start_ms'],'PREPARATION_WINDOW')
    save(DATA/'attempt.json',dict(run_id=RUN,at_ms=now(),maximum_attempts=1))
    # No HTTP/auth/Schedule/NTP or full protected-host probe inside short window.
    check_local_ready(c,t,now());verify_guards(t,Budget(time.monotonic()+10))
    listeners=cmd('ss','-H','-ltn',timeout=1).stdout.decode().splitlines()
    need(not any(l.split()[3].rsplit(':',1)[-1]==str(PORT) for l in listeners),'PORT_IN_USE')
    start_own('redis',t)
    from redis_io import public_snapshot
    ready_until=time.monotonic()+10
    while True:
        try:initial=public_snapshot();break
        except OSError:
            need(time.monotonic()<ready_until,'REDIS_START_READINESS_TIMEOUT');time.sleep(.1)
    need(all(v is None or v==[] for v in initial['streams'].values()),'EMPTY_NEW_NAMESPACE')
    save(DATA/'redis-before.json',initial)
    while now()<t['start_ms']:time.sleep(max(0,min(.2,(t['start_ms']-now())/1000)))
    check_local_ready(c,t,now());verify_guards(t,Budget(time.monotonic()+10))
    start_fence('md',t);start_own('md',t)
    save(DATA/'launch.json',dict(status='MD_RUNNING_NOT_QUALIFIED',at_ms=now(),historical_catchup_not_live=True))
    print('MD_RUNNING_NOT_QUALIFIED')
def stop(emergency=False):
    need(B==INSTALL and os.geteuid()==0,'ROOT_INSTALLED_STOP_ONLY')
    t=load(DATA/'stop-policy.json')['timing'];need(now()>=t['emergency_ms' if emergency else 'normal_stop_ms'],'EARLY_TIMER')
    stop_owned(emergency)
def stop_owned(emergency=False,abort=False,rescue=False):
    from containment import stop_all
    from types import SimpleNamespace
    return stop_all(SimpleNamespace(**globals()),emergency,abort,rescue)
def finish():
    need(B==INSTALL and os.geteuid()==0,'ROOT_INSTALLED_FINISH')
    t=load(DATA/'stop-policy.json')['timing'];need(now()>=t['hard_deadline_ms'],'EARLY_FINISH')
    safety=stop_owned(emergency=True,rescue=True)
    from analysis import summarize
    states={}
    for role,item in safety['roles'].items():
        witness=item.get('witness') or {}
        states[role]=witness.get('state') or dict(ExecMainPID='0',ExecMainExitTimestampMonotonic='0',
            Result='unproven',ExecMainCode='0',ExecMainStatus='0',InvocationID='',ownership_unproven=True)
    closed=all(r['contained'] for r in safety['roles'].values())
    for name in ['gateway.jsonl','redis.log']:
        with (DATA/name).open('rb') as f:os.fsync(f.fileno())
    for role in ['md','redis']:
        save(DATA/('journal-'+role+'.txt'),cmd('journalctl','-b','-u',unit(role),'--no-pager','-o','short-iso',timeout=15).stdout)
    save(DATA/'safety-latches.json',[load(p) for p in TMP.glob('safety-force-*.json')])
    final_protected=protected_state();save(DATA/'protected-after.json',final_protected)
    result=summarize(DATA,t,states,closed,final_protected==load(B/'reference/protected-baseline.json'))
    save(DATA/'result.json',result)
    print(enc(result).decode())
def main():
    action=__import__('sys').argv[1];need(action in ['install','arm','prepare','stop','emergency','finish'],'ACTION')
    if action in ['install','arm','prepare']:globals()[action]()
    elif action=='finish':finish()
    else:stop(action=='emergency')
if __name__=='__main__':
    try:main()
    except Exception as e:
        # A failed preparation never retries. Existing independent STOP timers
        # remain armed even when provider/private input/package checks fail.
        action=__import__('sys').argv[1]
        if action=='prepare' and (DATA/'stop-policy.json').exists():
            try:stop_owned(abort=True)
            except Exception:pass
        print(enc(dict(status='HOLD_NO_RETRY',phase=action,reason=str(e) if isinstance(e,Hold) else type(e).__name__)).decode())
        raise SystemExit(1)
