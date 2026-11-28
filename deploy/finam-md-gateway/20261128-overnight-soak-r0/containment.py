"""Bounded own-resource STOP. Safety dispatch does not depend on an exporter."""
import multiprocessing as mp
import time, uuid
from common import *

def _write(path,value):
    try:save(Path(path),value)
    except Exception:raise SystemExit(1)
def record(path,value,end):
    # fsync can block. It cannot consume the manager/signal budget indefinitely.
    left=end-time.monotonic()
    if left<=.01:return False
    child=mp.get_context('fork').Process(target=_write,args=(str(path),value));child.start()
    child.join(min(.12,left))
    if child.is_alive():
        child.terminate();child.join(.01)
        if child.is_alive():child.kill();child.join(.01)
        return False
    return child.exitcode==0
def _proof(api,role,s,budget):
    need(api.terminal(role,s),'SUBTREE_OR_JOB_STILL_PRESENT')
    # Cgroup.events reports descendants, not merely leaf cgroup.procs.
    other=api.verify_own(role,budget);need(s==other,'MANAGER_CHANGED_DURING_EMPTY_PROBE')
    owner=api.load(api.DATA/('owner-'+role+'.json')) if (api.DATA/('owner-'+role+'.json')).exists() else None
    evidence=None;error=None
    try:
        from exit_witness import read_evidence
        evidence=read_evidence(api.DATA,role,api.load(api.DATA/'stop-policy.json')['timing'])
    except Exception as e:error=str(e) if isinstance(e,Hold) else type(e).__name__
    # Missing exit evidence must never inhibit containment or the Redis snapshot.
    return dict(run_id=RUN,role=role,boot_id=boot(),invocation_id=evidence['facts']['InvocationID'] if evidence else s['InvocationID'],
        owner=owner,unit_sha256=api.load(api.DATA/'stop-policy.json')['unit_sha256'][role],
        observed_mono_us=time.monotonic_ns()//1000,observed_at_ms=now(),
        subtree_empty=True,pending_job=job_id(s),main_pid=int(s['MainPID']),control_pid=int(s['ControlPID']),
        active_state=s['ActiveState'],state=s,exit_witness_sha256=evidence['sha256'] if evidence else None,
        exit_facts=evidence['facts'] if evidence else None,exit_evidence_error=error)
def one_role(api,role,emergency,end,event_dir):
    budget=Budget(end);out=dict(role=role,status='HOLD_UNPROVEN',contained=False,forced=False,
        logging_complete=True,witness=None,signals=[])
    def put(name,value):
        ok=record(event_dir/(role+'-'+name+'.json'),value,end);out['logging_complete'] &= ok;return ok
    try:
        api.revoke(role) # queued gate must fail even if the START reply was lost
        s=api.verify_own(role,budget)
        if job_id(s) and (s['ActiveState']=='activating' or int(s.get('ExecMainPID','0'))==0):
            job=job_id(s)
            put('cancel-intent',dict(unit=unit(role),job_id=job,boot_id=boot(),at_ms=now()))
            latest=api.verify_own(role,budget);need(job_id(latest)==job,'START_JOB_REPLACED')
            api.cmd('systemctl','cancel',str(job),timeout=.4,budget=budget,allowed=(0,1,3,5))
            s=api.verify_own(role,budget)
        if not api.terminal(role,s):
            signal='SIGKILL' if emergency else 'SIGINT' if role=='md' else 'SIGTERM'
            out['forced']=emergency
            intent=dict(unit=unit(role),boot_id=boot(),invocation_id=s['InvocationID'],
                signal=signal,at_ms=now(),mono_us=time.monotonic_ns()//1000)
            if emergency:
                # Independent tmpfs latch survives a lost/failed disk receipt.
                out['logging_complete'] &= record(TMP/('safety-force-'+role+'-'+uuid.uuid4().hex+'.json'),intent,end)
            put('signal-intent',intent) # loss stays unqualified, but cannot block safety
            api.verify_own(role,budget)
            if emergency:
                api.cmd('systemctl','kill','--kill-whom=all','--signal=SIGKILL',unit(role),timeout=.4,budget=budget,allowed=(0,1,3,5))
            else:api.cmd('systemctl','stop','--no-block',unit(role),timeout=.4,budget=budget,allowed=(0,1,3,5))
            out['signals'].append(signal)
        while True:
            s=api.verify_own(role,budget)
            if api.terminal(role,s):break
            time.sleep(min(.03,budget.left()))
        out['witness']=_proof(api,role,s,budget)
        out['contained']=True;out['status']='CONTAINED_NOT_QUALIFIED'
        put('empty-witness',out['witness'])
    except Exception as e:out['reason']=str(e) if isinstance(e,Hold) else type(e).__name__
    return out
def _worker(api,role,emergency,end,directory,pipe):
    try:pipe.send(one_role(api,role,emergency,end,Path(directory)))
    except Exception:pass
    finally:pipe.close()
def lanes(api,roles,emergency,end,directory):
    ctx=mp.get_context('fork');workers={};results={}
    for role in roles:
        receiver,sender=ctx.Pipe(duplex=False)
        child=ctx.Process(target=_worker,args=(api,role,emergency,end,str(directory),sender))
        child.start();sender.close();workers[role]=(child,receiver)
    # Both resources already run independently, so a blocked first cannot
    # prevent dispatch to the other one. No command may exceed shared end.
    for role,(child,pipe) in workers.items():
        child.join(max(0,end-time.monotonic()))
        if child.is_alive():
            child.terminate();child.join(.01)
            if child.is_alive():child.kill();child.join(.01)
        if pipe.poll():
            try:results[role]=pipe.recv()
            except EOFError:pass
        results.setdefault(role,dict(role=role,status='HOLD_WORKER_UNPROVEN',contained=False,forced=emergency,logging_complete=False,witness=None))
        pipe.close()
    return results
def _snapshot(target,witness):
    try:
        from redis_io import public_snapshot
        path=Path(target);pending=path.with_name(path.name+'.pending-'+uuid.uuid4().hex)
        value=public_snapshot();value['writer_stop_witness_sha256']=sha(enc(witness))
        need(value['captured_at_ms']>=witness['observed_at_ms'],'SNAPSHOT_BEFORE_WRITER_STOP')
        raw=enc(value)
        save(pending,raw);need(not path.exists(),'SNAPSHOT_ALREADY_PRESENT');pending.rename(path)
        fd=os.open(path.parent,os.O_RDONLY|os.O_DIRECTORY)
        try:os.fsync(fd)
        finally:os.close(fd)
        # This describes durable DATA, not successful worker completion. Only
        # the parent can attest exit0 after join and seal the final receipt.
        save(path.parent/'snapshot-worker.json',dict(schema='finam.md.export-worker.v1',run_id=RUN,
            worker_pid=os.getpid(),snapshot_name=path.name,snapshot_sha256=sha(raw),snapshot_bytes=len(raw),
            writer_stop_witness_sha256=sha(enc(witness)),snapshot_durable_mono_us=time.monotonic_ns()//1000,
            snapshot_durable_at_ms=now()))
    except Exception:raise SystemExit(1)

def seal_export_completion(api,end,witness,pid,started):
    raw=trusted(api.DATA/'snapshot-worker.json');worker=decode(raw)
    t=api.load(api.DATA/'stop-policy.json')['timing']
    dispatch=(t['redis_stop_ms']-t['wall_mono_offset_ms'])*1000
    observed=time.monotonic_ns()//1000;limit=int(end*1000000)
    need(t['run_id']==RUN and worker['schema']=='finam.md.export-worker.v1' and worker['run_id']==RUN
        and worker['worker_pid']==pid and worker['snapshot_name']=='redis-after-md-stop.json'
        and worker['writer_stop_witness_sha256']==sha(enc(witness)),'EXPORT_WORKER_IDENTITY')
    need(started<=worker['snapshot_durable_mono_us']<=observed<=limit<dispatch
        and 0<limit-started<=12000000,'EXPORT_COMPLETION_TOO_LATE')
    receipt=dict(schema='finam.md.export-completion.v1',run_id=RUN,boot_id=t['boot_id'],timing_sha256=sha(enc(t)),
        snapshot_name=worker['snapshot_name'],snapshot_sha256=worker['snapshot_sha256'],snapshot_bytes=worker['snapshot_bytes'],
        writer_stop_witness_sha256=worker['writer_stop_witness_sha256'],worker_receipt_sha256=sha(raw),
        worker_pid=pid,worker_exit_code=0,worker_joined=True,started_mono_us=started,observed_mono_us=observed,observed_at_ms=now(),
        budget_end_mono_us=limit,redis_dispatch_mono_us=dispatch)
    path=api.DATA/'snapshot-completion.json'
    if not record(path,receipt,end):return False
    # Lost/failed fsync/record, timeout after rename, or late parent completion
    # never gets snapshot_saved=True, even if either file is already visible.
    return trusted(path)==enc(receipt) and time.monotonic()<=end
def snapshot_bounded(api,end,witness):
    started=time.monotonic_ns()//1000
    child=mp.get_context('fork').Process(target=_snapshot,args=(str(api.DATA/'redis-after-md-stop.json'),witness));child.start()
    child.join(max(0,min(12,end-time.monotonic())))
    if child.is_alive():child.terminate();child.join(.01)
    if child.is_alive():child.kill();child.join(.01)
    if child.exitcode!=0 or time.monotonic()>end:return False
    return seal_export_completion(api,end,witness,child.pid,started)
def _redis_at(api,dispatch,end,directory,pipe):
    # Already forked before MD STOP/export. No exporter completion dependency.
    while time.monotonic()<dispatch:time.sleep(max(0,min(.05,dispatch-time.monotonic())))
    _worker(api,'redis',False,end,directory,pipe)

def normal_stop(api,t,absolute,directory):
    ctx=mp.get_context('fork');receiver,sender=ctx.Pipe(duplex=False)
    dispatch=(t['redis_stop_ms']-t['wall_mono_offset_ms'])/1000
    end=absolute-.5
    child=ctx.Process(target=_redis_at,args=(api,dispatch,end,str(directory),sender));child.start();sender.close()
    result={'md':dict(role='md',contained=False,forced=False,logging_complete=False,witness=None,status='HOLD_WORKER_UNPROVEN')}
    try:
        result.update(lanes(api,['md'],False,min(dispatch-1,time.monotonic()+10),directory))
        if result['md']['contained'] and time.monotonic()<dispatch-.5:
            result['md']['snapshot_saved']=snapshot_bounded(api,min(dispatch-.5,time.monotonic()+12),result['md']['witness'])
    except Exception as error:
        result['md']['snapshot_saved']=False;result['md']['export_error']=type(error).__name__
    finally:
        if not result['md'].get('snapshot_saved'):
            try:record(api.DATA/'snapshot-HOLD.json',dict(status='INCOMPLETE_PUBLIC_EXPORT_NO_STOP_EXTENSION',run_id=RUN),min(end,time.monotonic()+.2))
            except Exception:pass
        child.join(max(0,end-time.monotonic()))
        if child.is_alive():child.terminate();child.join(.01)
        if child.is_alive():child.kill();child.join(.01)
        try:
            result['redis']=receiver.recv() if receiver.poll() else dict(role='redis',contained=False,forced=False,logging_complete=False,witness=None,status='HOLD_WORKER_UNPROVEN')
        except EOFError:result['redis']=dict(role='redis',contained=False,forced=False,logging_complete=False,witness=None,status='HOLD_WORKER_UNPROVEN')
        receiver.close()
    return result
def stop_all(api,emergency=False,abort=False,rescue=False):
    t=api.load(api.DATA/'stop-policy.json')['timing'];mono=time.monotonic()
    absolute=(t['hard_deadline_ms']-t['wall_mono_offset_ms'])/1000
    late=mono>=absolute-.1
    # Post-deadline rescue is permitted only for containment, never credit.
    end=mono+5 if late else min(absolute-.15,mono+(4.5 if emergency else 18))
    kind='finish-rescue' if rescue else 'abort' if abort else 'emergency' if emergency else 'stop'
    directory=api.DATA/('stop-events-'+kind+'-'+uuid.uuid4().hex[:10])
    try:api.mkdir(directory,0o700)
    except Exception:directory=api.DATA # still try containment; logging becomes incomplete
    if emergency or abort:
        result=lanes(api,['md','redis'],True,end,directory)
    else:
        result=normal_stop(api,t,absolute,directory)
    value=dict(run_id=RUN,kind=kind,at_ms=now(),late=late,roles=result,
        forced=any(r.get('forced') for r in result.values()),
        logging_complete=all(r.get('logging_complete') for r in result.values()))
    record(directory/'request-result.json',value,time.monotonic()+.15)
    ok=record(api.DATA/(kind+'.json'),value,time.monotonic()+.2)
    return dict(value,aggregate_receipt_persisted=ok)
