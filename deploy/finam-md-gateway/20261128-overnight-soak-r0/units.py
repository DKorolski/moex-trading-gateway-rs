"""Host-systemd render only. No service actions on import."""
from common import *

def base(user,group):return f'''Type=exec
User={user}
Group={group}
Restart=no
Delegate=no
NoNewPrivileges=yes
CapabilityBoundingSet=
AmbientCapabilities=
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
UMask=0077
KillMode=control-group
KillSignal=SIGINT
TimeoutStopSec=15s
Environment=TZ=UTC LANG=C.UTF-8
UnsetEnvironment=LD_PRELOAD LD_LIBRARY_PATH FINAM_MD_DRIVER_FIXTURE FINAM_MD_TEST_REDIS_URL
'''
def services():
    duration=contract()['duration_seconds']
    return {unit('md'):f'''[Unit]
Description=Bounded MD-only gateway; no models/orders/retry
CollectMode=inactive
[Service]
{base('moex-signal-shadow','moex-signal-shadow')}ExecCondition=/usr/bin/test -f {TMP}/permit-md.json
ExecStartPre={INSTALL}/bin/finam-md-gateway check-config {TMP}/gateway.private.json
ExecStart=/usr/bin/python3 -B {INSTALL}/service_gate.py md
ExecStopPost=!/usr/bin/python3 -B {INSTALL}/exit_witness.py md
ReadOnlyPaths={TMP}
ReadWritePaths={DATA}/exit
RuntimeMaxSec={duration}s
CPUQuota=100%
MemoryMax=768M
TasksMax=128
StandardOutput=append:{DATA}/gateway.jsonl
StandardError=append:{DATA}/gateway.jsonl
''',unit('redis'):f'''[Unit]
Description=Dedicated bounded MD Redis; never legacy DB0
CollectMode=inactive
[Service]
{base('redis','redis')}ExecStart=/usr/bin/python3 -B {INSTALL}/service_gate.py redis
ExecStopPost=!/usr/bin/python3 -B {INSTALL}/exit_witness.py redis
ReadOnlyPaths={TMP}
ReadWritePaths={DATA}/redis
ReadWritePaths={DATA}/exit
RuntimeMaxSec={duration+240}s
CPUQuota=50%
MemoryMax=256M
TasksMax=64
KillSignal=SIGTERM
StandardOutput=append:{DATA}/redis.log
StandardError=append:{DATA}/redis.log
'''}
def controllers(t):
    out={}
    for role,action in [('prepare','prepare'),('stop','stop'),('emergency','emergency'),('finish','finish')]:
        name=unit(role);out[name]=f'''[Unit]
Description=One-shot MD-only {role}; own units only
[Service]
Type=oneshot
User=root
Restart=no
UMask=0077
Environment=TZ=UTC PYTHONDONTWRITEBYTECODE=1
ExecStart=/usr/bin/python3 -B {INSTALL}/md_operator.py {action}
TimeoutStartSec={240 if role=='prepare' else 120 if role=='finish' else 30}s
'''
        at=rfc(t[{'prepare':'prepare_ms','stop':'normal_stop_ms','emergency':'emergency_ms','finish':'hard_deadline_ms'}[role]]).replace('T',' ').replace('Z',' UTC')
        out[name[:-8]+'.timer']=f'''[Unit]
Description=Exact-date one-shot MD {role}
[Timer]
OnCalendar={at}
AccuracySec=1us
RandomizedDelaySec=0
Persistent=false
Unit={name}
[Install]
WantedBy=timers.target
'''
    return out
def verify_guards(t,budget=None):
    expected=controllers(t);result={}
    for role in ['stop','emergency','finish']:
        for suffix in ['service','timer']:
            n=unit(role)[:-8]+'.'+suffix
            need(protected(Path('/etc/systemd/system')/n).read_bytes()==expected[n].encode(),'EXACT_GUARD_BYTES')
            v=fields(cmd('systemctl','show',n,'-p','DropInPaths',timeout=1,budget=budget).stdout);need(v['DropInPaths']=='','GUARD_DROPINS')
        n=unit(role)[:-8]+'.timer'
        v=fields(cmd('systemctl','show',n,'-p','ActiveState','-p','NextElapseUSecRealtime','-p','AccuracyUSec','-p','RandomizedDelayUSec','-p','Persistent',timeout=1,budget=budget).stdout)
        stamp=rfc(t[{'stop':'normal_stop_ms','emergency':'emergency_ms','finish':'hard_deadline_ms'}[role]]).replace('T',' ').replace('Z',' UTC')
        need(v['ActiveState']=='active' and v['NextElapseUSecRealtime'].endswith(stamp) and v['AccuracyUSec']=='1us'
            and v['RandomizedDelayUSec']=='0' and v['Persistent']=='no','GUARDS_NOT_ARMED')
        result[role]=v
    return result
