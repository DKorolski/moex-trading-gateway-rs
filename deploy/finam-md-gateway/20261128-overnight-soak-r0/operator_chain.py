"""Reviewed future procedure only. No actions on import, no self-authorization.
External root approval must match exact manifest/review and user install/arm scope.
Source authority/host/auth/guards/START/STOP remain in unchanged md_operator.
"""
import sys
from pathlib import Path
import common as c,md_operator as op
from resource_observer import unit_body,observer_unit
def path():return Path('/etc/systemd/system')/observer_unit(c.RUN)
def body():return unit_body(c.RUN,c.INSTALL,c.DATA,c.contract()['duration_seconds']).encode()
def install():
    op.require_official_calendar(c.contract(),c.now())
    op.install() # original exact integrity/external approval/date/host gates
    c.need(not path().exists() and not path().is_symlink(),'NEW_OBSERVER_UNIT_REQUIRED')
    c.mkdir(c.DATA/'telemetry',0o700);c.save(path(),body(),0o644)
    c.cmd('systemctl','daemon-reload');c.same_protected()
    print('INSTALLED_MD_REDIS_PASSIVE_OBSERVER_NOT_ARMED')
def arm():
    c.need(c.B==c.INSTALL,'INSTALLED_OPERATOR_ONLY')
    op.require_official_calendar(c.contract(),c.now());c.authority(True)
    c.need(c.protected(path()).read_bytes()==body(),'EXACT_OBSERVER_BYTES')
    props=c.fields(c.cmd('systemctl','show',observer_unit(c.RUN),'-p','MainPID','-p','ExecMainPID','-p','ActiveState','-p','DropInPaths').stdout)
    c.need(props['MainPID']==props['ExecMainPID']=='0' and props['ActiveState']=='inactive' and props['DropInPaths']=='','FRESH_OBSERVER_ONLY')
    # Only the source arm prepares secrets, freezes T/H and arms safety guards.
    # Observer has no provider/safety authority and starts before MD's T.
    try:
        op.arm()
        t=c.load(c.DATA/'timing.json');c.need(c.now()<t['start_ms'],'OBSERVER_MISSED_START')
        c.cmd('systemctl','start',observer_unit(c.RUN),timeout=5)
        c.need(c.now()<t['start_ms'],'OBSERVER_MISSED_START')
        c.save(c.DATA/'telemetry/arming.json',dict(run_id=c.RUN,at_ms=c.now(),passive_observer_started=True,source_guards_already_armed=True))
    except Exception:
        # No rearm/retry. Revoke launch, retain original guards, contain only
        # exact own namespace if any source dispatch already happened.
        try:c.cmd('systemctl','stop',c.unit('prepare').replace('.service','.timer'),allowed=(0,1,5),timeout=1)
        finally:
            try:
                if (c.DATA/'stop-policy.json').exists():op.stop_owned(abort=True)
            finally:c.cmd('systemctl','stop',observer_unit(c.RUN),allowed=(0,1,5),timeout=5)
        raise
def main():
    c.need(len(sys.argv)==2 and sys.argv[1] in ('install','arm'),'ACTION')
    globals()[sys.argv[1]]()
if __name__=='__main__':main()
