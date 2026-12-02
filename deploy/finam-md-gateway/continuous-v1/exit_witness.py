#!/usr/bin/env python3
"""Root-owned ExecStopPost witness: no secrets/state reads, no forced actions.

Service outcome and physical containment are separate facts. This hook cannot
prove a hard deadline for an unbounded run or a durable application checkpoint.
"""
import json
import os
from pathlib import Path
import subprocess
import time

UNIT = 'finam-md-continuous-v1.service'
DEST = Path('/var/lib/finam-md-continuous-exit-v1')
PROPERTIES = ('MainPID', 'ControlGroup', 'Result', 'ExecMainCode', 'ExecMainStatus', 'NRestarts')

def assess(env, properties, cgroup_events):
    code, status = env.get('EXIT_CODE'), env.get('EXIT_STATUS')
    contained = None
    if cgroup_events is not None:
        fields = dict(line.split() for line in cgroup_events.splitlines() if len(line.split()) == 2)
        if fields.get('populated') in ('0', '1'):
            contained = fields['populated'] == '0'
    # Signal 9 can also be numeric. Any non-success result is not nominal STOP.
    forced = code in ('killed', 'dumped') and status in ('KILL', '9')
    return {'schema': 'finam.md.continuous-exit-witness.v1', 'at_unix_ns': time.time_ns(),
        'service_result': env.get('SERVICE_RESULT', 'UNKNOWN'), 'exit_code': code, 'exit_status': status,
        'main_success': env.get('SERVICE_RESULT') == 'success' and code == 'exited' and status == '0',
        'physical_containment': contained, 'main_forced_kill_observed': forced,
        'other_forced_actions': 'UNKNOWN_NOT_INFERRED_FROM_MAIN_EXIT',
        'hard_deadline_proven': False, 'continuous_has_no_run_deadline': True,
        'application_checkpoint_verified': False, 'properties': properties,
        'orders': False, 'models_attached': False}

def main():
    if os.geteuid() != 0:
        raise RuntimeError('root-owned witness only')
    p = subprocess.run(['systemctl', 'show', UNIT, *['--property='+x for x in PROPERTIES]],
        check=True, capture_output=True, timeout=3, text=True)
    properties = dict(line.split('=', 1) for line in p.stdout.splitlines() if '=' in line)
    if set(properties) != set(PROPERTIES):
        raise RuntimeError('incomplete systemd witness')
    events = None
    if properties['ControlGroup'] == '/system.slice/'+UNIT:
        try:
            events = Path('/sys/fs/cgroup'+properties['ControlGroup']+'/cgroup.events').read_text()
        except OSError:
            pass
    receipt = assess(os.environ, properties, events)
    m = DEST.lstat()
    if not DEST.is_dir() or DEST.is_symlink() or m.st_uid != 0 or m.st_mode & 0o777 != 0o700:
        raise RuntimeError('unsafe witness destination')
    path = DEST / ('exit-'+str(receipt['at_unix_ns'])+'.json')
    # Managed offload, never silent deletion of earlier exit evidence.
    entries = list(DEST.iterdir())
    if len(entries) >= 4096 or sum(p.lstat().st_size for p in entries) > 16*1024*1024:
        raise RuntimeError('exit evidence quota: operator offload required')
    raw = json.dumps(receipt, sort_keys=True, separators=(',', ':')).encode()
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, 'wb') as f:
        f.write(raw); f.flush(); os.fsync(f.fileno())
    directory = os.open(DEST, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)
    if path.read_bytes() != raw:
        raise RuntimeError('exit receipt readback failed')

if __name__ == '__main__':
    main()
