"""Root ExecStopPost receipt before unit GC; not a subtree-empty witness.

No secrets, provider calls, signalling or retries. A later root STOP collector
must separately prove empty cgroup/no-job and bind this exact durable receipt.
"""
import signal,sys
from common import *

IDENTITY=('InvocationID','ExecMainPID','ExecMainStartTimestampMonotonic')
def status_number(kind,value):
    need(kind in ('exited','killed','dumped'),'EXIT_KIND')
    if kind=='exited':
        need(re.fullmatch(r'\d{1,3}',value) is not None and 0<=int(value)<=255,'EXIT_STATUS')
        return str(int(value))
    name=value if value.startswith('SIG') else 'SIG'+value
    need(name in signal.Signals.__members__,'EXIT_SIGNAL')
    return str(int(signal.Signals[name]))

def validate(value,role,t,policy,owner,intent,start):
    need(role in ('md','redis') and value['schema']=='finam.md.exit-witness.v1','EXIT_SCHEMA_ROLE')
    need(value['run_id']==t['run_id']==policy['run_id']==RUN and value['role']==role,'EXIT_RUN_ROLE')
    need(value['boot_id']==t['boot_id']==intent['boot_id'] and policy['timing']==t,'EXIT_BOOT_TIMING')
    need(value['unit']==intent['unit']==unit(role) and value['unit_sha256']==intent['unit_sha256']==policy['unit_sha256'][role],'EXIT_UNIT_PIN')
    need(value['manifest_sha256']==policy['manifest_sha256'],'EXIT_PACKAGE_PIN')
    need(value['intent_id']==intent['intent_id'] and start['intent_id']==intent['intent_id'],'EXIT_INTENT')
    need(value['owner']==owner and all(start['state'][k]==owner[k] for k in IDENTITY),'EXIT_START_OWNER')
    need(re.fullmatch(r'[0-9a-f]{32}',owner['InvocationID']) is not None and int(owner['InvocationID'],16)>0
        and int(owner['ExecMainPID'])>0,'EXIT_OWNER_IDENTITY')
    lo=t['start_ms'] if role=='md' else t['prepare_ms'];hi=t['start_before_ms'] if role=='md' else t['start_ms']
    need(start['qualification_eligible'] is True and lo<=start['at_ms']<hi
        and lo<=int(owner['ExecMainStartTimestampMonotonic'])//1000+t['wall_mono_offset_ms']<hi
        and abs(start['at_ms']-start['mono_us']//1000-t['wall_mono_offset_ms'])<=100,'EXIT_START_ELIGIBILITY')
    s=value['manager_state']
    need(all(s[k]==owner[k] for k in IDENTITY) and value['invocation_id']==owner['InvocationID'],'EXIT_INVOCATION')
    need(s['FragmentPath']==str(Path('/etc/systemd/system')/unit(role)) and s['DropInPaths']==''
        and s['User']==('moex-signal-shadow' if role=='md' else 'redis'),'EXIT_UNIT_STATE')
    need(s['ActiveState']=='deactivating' and s['MainPID']=='0' and s['ControlGroup']=='/system.slice/'+unit(role)
        and type(value['collector_pid']) is int and int(s['ControlPID'])==value['collector_pid']>0,'EXIT_STOP_POST_PROCESS')
    need(value['collector_uid']==0 and value['collector_cgroup']=='/system.slice/'+unit(role)
        and value['collector_nnp']==1 and value['collector_caps']==dict(CapEff=0,CapPrm=0,CapInh=0,CapAmb=0),'EXIT_COLLECTOR_BOUNDARY')
    exited=int(s['ExecMainExitTimestampMonotonic']);observed=value['observed_mono_us']
    need(type(observed) is int and intent['requested_mono_us']<=int(owner['ExecMainStartTimestampMonotonic'])<exited<=observed,'EXIT_MONOTONIC_ORDER')
    need(type(value['observed_at_ms']) is int and abs(value['observed_at_ms']-observed//1000-t['wall_mono_offset_ms'])<=100,'EXIT_CLOCK_MAPPING')
    env=value['exit_environment'];code={'exited':'1','killed':'2','dumped':'3'}.get(env['EXIT_CODE'])
    need(code is not None and s['ExecMainCode']==code and s['ExecMainStatus']==status_number(env['EXIT_CODE'],env['EXIT_STATUS'])
        and s['Result']==env['SERVICE_RESULT'],'EXIT_MANAGER_ENVIRONMENT')
    return dict(provenance='root_exec_stop_post',**{k:s[k] for k in
        (*IDENTITY,'ExecMainExitTimestampMonotonic','ExecMainCode','ExecMainStatus','Result')})

def read_evidence(root,role,t):
    root=Path(root);raw=trusted(root/'exit'/('exit-'+role+'.json'));value=decode(raw)
    items={n:decode(trusted(root/n)) for n in ['stop-policy.json','owner-'+role+'.json','intent-'+role+'.json','start-'+role+'.json']}
    facts=validate(value,role,t,items['stop-policy.json'],items['owner-'+role+'.json'],items['intent-'+role+'.json'],items['start-'+role+'.json'])
    return dict(facts=facts,receipt=value,sha256=sha(raw))

def capture(role):
    need(role in ('md','redis') and B==INSTALL and os.geteuid()==0,'ROOT_INSTALLED_EXIT_HOOK_ONLY')
    items={n:decode(trusted(DATA/n)) for n in ['stop-policy.json','owner-'+role+'.json','intent-'+role+'.json','start-'+role+'.json']}
    policy=items['stop-policy.json'];t=policy['timing'];need(boot()==t['boot_id'],'EXIT_CURRENT_BOOT')
    from md_operator import verify_own
    s=verify_own(role,Budget(time.monotonic()+1))
    proc=dict(line.split(':',1) for line in Path('/proc/self/status').read_text().splitlines() if ':' in line)
    group=Path('/proc/self/cgroup').read_text().strip();need(group.startswith('0::'),'EXIT_CGROUP_V2')
    value=dict(schema='finam.md.exit-witness.v1',run_id=RUN,role=role,boot_id=t['boot_id'],unit=unit(role),
        unit_sha256=policy['unit_sha256'][role],manifest_sha256=policy['manifest_sha256'],intent_id=items['intent-'+role+'.json']['intent_id'],
        owner=items['owner-'+role+'.json'],invocation_id=os.environ.get('INVOCATION_ID'),manager_state=s,
        collector_pid=os.getpid(),collector_uid=os.geteuid(),collector_cgroup=group[3:],
        collector_nnp=int(proc['NoNewPrivs']),collector_caps={k:int(proc[k],16) for k in ['CapEff','CapPrm','CapInh','CapAmb']},
        observed_at_ms=now(),observed_mono_us=time.monotonic_ns()//1000,
        exit_environment={k:os.environ.get(k,'') for k in ['SERVICE_RESULT','EXIT_CODE','EXIT_STATUS']})
    validate(value,role,t,policy,items['owner-'+role+'.json'],items['intent-'+role+'.json'],items['start-'+role+'.json'])
    from containment import record
    path=DATA/'exit'/('exit-'+role+'.json')
    need(record(path,value,time.monotonic()+.5),'EXIT_PERSIST_FAILED_OR_TIMEOUT')
    need(trusted(path)==enc(value),'EXIT_DURABLE_REREAD')
    # Last command, no provider/cleanup/signalling or potentially slow work here.

if __name__=='__main__':
    try:capture(sys.argv[1])
    except Exception as error:
        print(enc(dict(schema='finam.md.exit-hook-failure.v1',reason=str(error) if isinstance(error,Hold) else type(error).__name__)).decode(),file=sys.stderr)
        raise SystemExit(1)
