"""Synthetic-only immutable receipt constructor; no host/provider operations."""
from pathlib import Path
import common as c
import exit_witness as ew

def receipt(role,t,state):
    observed=t['start_ms']+1000 if role=='md' else t['prepare_ms']+1000
    started=(observed-t['wall_mono_offset_ms'])*1000
    owner={k:state[k] for k in ['InvocationID','ExecMainPID']};owner['ExecMainStartTimestampMonotonic']=str(started)
    policy=dict(run_id=c.RUN,timing=t,manifest_sha256='fixture-manifest',unit_sha256={r:'pin-'+r for r in ['md','redis']})
    intent=dict(boot_id=t['boot_id'],unit=c.unit(role),unit_sha256='pin-'+role,requested_mono_us=started-100,intent_id='fixture-'+role)
    raw=dict(state,**owner,ActiveState='inactive',MainPID='0',ControlPID='0',Job='',
        FragmentPath='/etc/systemd/system/'+c.unit(role),DropInPaths='',User='moex-signal-shadow' if role=='md' else 'redis')
    start=dict(at_ms=observed,mono_us=started,qualification_eligible=True,intent_id=intent['intent_id'],state=dict(raw))
    pid=900 if role=='md' else 901
    manager=dict(raw,ActiveState='deactivating',ControlPID=str(pid),FragmentPath='/etc/systemd/system/'+c.unit(role),
        DropInPaths='',ControlGroup='/system.slice/'+c.unit(role),User='moex-signal-shadow' if role=='md' else 'redis')
    when=int(state['ExecMainExitTimestampMonotonic'])+1000
    code={'1':'exited','2':'killed','3':'dumped'}[state['ExecMainCode']]
    status=state['ExecMainStatus'] if code=='exited' else ew.signal.Signals(int(state['ExecMainStatus'])).name[3:]
    value=dict(schema='finam.md.exit-witness.v1',run_id=c.RUN,role=role,boot_id=t['boot_id'],unit=c.unit(role),
        unit_sha256='pin-'+role,manifest_sha256=policy['manifest_sha256'],intent_id=intent['intent_id'],owner=owner,
        invocation_id=owner['InvocationID'],manager_state=manager,collector_pid=pid,collector_uid=0,
        collector_cgroup='/system.slice/'+c.unit(role),collector_nnp=1,collector_caps=dict(CapEff=0,CapPrm=0,CapInh=0,CapAmb=0),
        observed_mono_us=when,observed_at_ms=when//1000+t['wall_mono_offset_ms'],
        exit_environment=dict(SERVICE_RESULT=state['Result'],EXIT_CODE=code,EXIT_STATUS=status))
    return policy,owner,intent,start,value,raw

def write(root,role,t,state):
    root=Path(root);policy,owner,intent,start,value,raw=receipt(role,t,state)
    (root/'exit').mkdir(exist_ok=True)
    files={'stop-policy.json':policy,'owner-'+role+'.json':owner,'intent-'+role+'.json':intent,
        'start-'+role+'.json':start,'exit/exit-'+role+'.json':value}
    for name,data in files.items():(root/name).write_bytes(c.enc(data))
    facts=ew.validate(value,role,t,policy,owner,intent,start)
    return raw,owner,facts,c.sha(c.enc(value))
