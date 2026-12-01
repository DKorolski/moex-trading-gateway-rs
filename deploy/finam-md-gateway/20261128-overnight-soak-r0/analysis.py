"""Conservative result summary. Raw evidence remains primary; no live/model credit."""
from collections import Counter
from common import *
from recovery_observation import stages,unavailable_inventory_stages
def outcome_axes(closed,mapping_ok,proven,states,deadline,safety_issues):
    """Additive diagnostics only. Never substitutes the strict legacy verdict."""
    physical=closed and mapping_ok and bool(proven) and all(proven.values()) and all(
        0<int(s['ExecMainExitTimestampMonotonic'])<=deadline for s in states.values())
    main={role:('UNPROVEN' if s.get('provenance')!='root_exec_stop_post' else
        'SUCCESS' if s.get('Result')=='success' and s.get('ExecMainCode')=='1' and s.get('ExecMainStatus')=='0' else 'FAILED')
        for role,s in states.items()}
    forced='RECORDED_FORCE_OR_UNCERTAINTY' if any(s.startswith('FORCED') for s in safety_issues) else (
        'UNKNOWN' if any('MISSING' in s or 'LOGGING' in s for s in safety_issues) else 'NOT_RECORDED')
    return dict(physical_containment_proven=physical,main_exit_outcomes=main,forced_action_evidence=forced)
def parse_logs(raw):
    events=[]
    for line in raw.splitlines():
        row=decode(line)
        if row.get('status')=='CONFIG_VALID_NOT_ADMITTED':
            # systemd ExecStartPre uses the same stdout file. This file-only
            # receipt is neither a lifecycle event nor successful auth/READY.
            need(not events and row.get('instruments')==['imoexf','usdrubf','riz6']
                and row.get('run_for_seconds')==contract()['duration_seconds'] and row.get('timeframe_seconds')==60
                and row.get('m10_enabled') is True and row.get('models_attached') is False
                and row.get('orders') is False,'CONFIG_RECEIPT_PROFILE')
            continue
        if row.get('schema')=='finam.md.service-gate.v1':
            need(row.get('status')!='REFUSED_NO_EXEC','SERVICE_GATE_REFUSED')
            need(row.get('run_id')==RUN and row.get('role')=='md','GATE_LOG_IDENTITY')
            continue
        need(row.get('schema') in ['finam.md.lifecycle.v1','finam.md.exit.v1'],'LOG_SCHEMA')
        if row['schema']=='finam.md.lifecycle.v1':
            need(row['run_id']==RUN and row['instrument'] in ['imoexf','usdrubf','riz6'],'LOG_IDENTITY')
            need(row['models_attached'] is False and row['orders'] is False,'CLOSED_SURFACE_LOG')
            events.append(row)
    for i in ['imoexf','usdrubf','riz6']:
        rows=[r for r in events if r['instrument']==i]
        # Concurrent M1/M10 emitters can acquire stdout after allocating seq.
        # Preserve file order, but require no missing/duplicated sequence values.
        need(sorted(r['sequence'] for r in rows)==list(range(1,len(rows)+1)),'LOG_SEQUENCE')
        need(len({r['pid'] for r in rows})<=1,'NO_SILENT_PROCESS_RESTART')
    return events
def safety_evidence(data,t,states,evidence):
    issues=[];receipts=[]
    if list(TMP.glob('safety-force-*.json')):issues.append('FORCED_TMPFS_LATCH_NO_CREDIT')
    for name in ['stop.json','emergency.json']:
        if not (data/name).exists():issues.append(name+'_RECEIPT_MISSING')
        else:receipts.append(load(data/name))
    receipts += [load(p) for p in data.glob('stop-events-*/request-result.json')]
    if (data/'abort.json').exists():issues.append('ABORTED_ATTEMPT')
    if list(data.glob('start-uncertain-*.json')):issues.append('AMBIGUOUS_START_NO_CREDIT')
    for p in data.glob('stop-events-*/*signal-intent.json'):
        if load(p).get('signal')=='SIGKILL':issues.append('FORCED_INTENT_NO_CREDIT')
    if any(r.get('forced') for r in receipts):issues.append('FORCED_OR_UNCERTAIN_COMPLETION')
    if any(not r.get('logging_complete',False) for r in receipts):issues.append('STOP_LOGGING_INCOMPLETE')
    policy=load(data/'stop-policy.json') if (data/'stop-policy.json').exists() else {}
    deadline=(t['hard_deadline_ms']-t['wall_mono_offset_ms'])*1000;proven={}
    for role,s in states.items():
        valid=[]
        for receipt in receipts:
            item=receipt.get('roles',{}).get(role,{});w=item.get('witness') or {};owner=w.get('owner') or {}
            if (item.get('contained') and item.get('logging_complete') and not item.get('forced')
                and role in evidence and w.get('exit_witness_sha256')==evidence[role]['sha256']
                and w.get('exit_facts')==s
                and w.get('exit_evidence_error') is None and owner==evidence[role]['receipt']['owner']
                and evidence[role]['receipt']['observed_mono_us']<=w.get('observed_mono_us',0)
                and w.get('subtree_empty') is True and w.get('pending_job')==w.get('main_pid')==w.get('control_pid')==0
                and w.get('boot_id')==t['boot_id'] and w.get('invocation_id')==s.get('InvocationID')==owner.get('InvocationID')
                and w.get('unit_sha256')==policy.get('unit_sha256',{}).get(role)
                and w.get('run_id')==RUN and w.get('role')==role and owner.get('ExecMainPID')==s.get('ExecMainPID')
                and w.get('unit_sha256') is not None and 0<int(s['ExecMainExitTimestampMonotonic'])<=w.get('observed_mono_us',0)<=deadline):
                valid.append(w)
        proven[role]=bool(valid)
        if not valid:issues.append(role.upper()+'_PREDEADLINE_EMPTY_WITNESS_MISSING')
    return issues,proven

def summarize(data,t,states,closed,protected_equal):
    data=Path(data);issues=[];events=[];raw_states=states;states={};evidence={};exit_errors={}
    from exit_witness import read_evidence,IDENTITY
    for role,raw in raw_states.items():
        try:
            value=read_evidence(data,role,t);facts=value['facts']
            need(all(raw.get(k)==value['receipt']['manager_state'][k] for k in ['FragmentPath','DropInPaths','User']),'EXIT_CURRENT_UNIT_IDENTITY')
            if int(raw.get('ExecMainPID','0')):
                need(all(raw[k]==facts[k] for k in (*IDENTITY,'ExecMainExitTimestampMonotonic','ExecMainCode','ExecMainStatus')),'EXIT_RAW_STATE_CONFLICT')
            for key in ['ExecMainStartTimestampMonotonic','ExecMainExitTimestampMonotonic','ExecMainCode','ExecMainStatus']:
                if int(raw.get(key,'0')):need(raw[key]==facts[key],'EXIT_RAW_FIELD_CONFLICT')
            if raw.get('InvocationID'):need(raw['InvocationID']==facts['InvocationID'],'EXIT_RAW_INVOCATION_CONFLICT')
            # A failed/timed-out ExecStopPost must not be hidden by its receipt.
            if raw.get('Result')!='success':issues.append(role.upper()+'_NONZERO_OR_FORCED_EXIT')
            evidence[role]=value;states[role]=facts
        except Exception as error:
            exit_errors[role]=str(error) if isinstance(error,Hold) else type(error).__name__
            issues.append(role.upper()+'_DURABLE_EXIT_EVIDENCE_MISSING_OR_INVALID')
            states[role]=dict(ExecMainPID='0',ExecMainExitTimestampMonotonic='0',Result='unproven',
                ExecMainCode='0',ExecMainStatus='0',InvocationID='')
    try:events=parse_logs((data/'gateway.jsonl').read_bytes())
    except Exception:issues.append('LOGS_INCOMPLETE_OR_INVALID')
    if not closed:issues.append('HARD_DEADLINE_SUBTREE_NOT_EMPTY')
    if not protected_equal:issues.append('PROTECTED_STATE_DRIFT')
    mapping_ok=abs(now()-time.monotonic_ns()//1000000-t['wall_mono_offset_ms'])<=100
    if not mapping_ok:issues.append('WALL_MONOTONIC_MAPPING_CHANGED')
    deadline=(t['hard_deadline_ms']-t['wall_mono_offset_ms'])*1000
    safe,proven=safety_evidence(data,t,states,evidence);issues+=safe
    for role,s in states.items():
        if role not in evidence:
            issues.append(role.upper()+'_EXIT_OUTCOME_UNPROVEN');continue
        if int(s['ExecMainPID'])==0:issues.append(role.upper()+'_NOT_STARTED')
        if not 0<int(s['ExecMainExitTimestampMonotonic'])<=deadline:issues.append(role.upper()+'_EXIT_DEADLINE_NOT_PROVEN')
        if s['Result']!='success' or s['ExecMainCode']!='1' or s['ExecMainStatus']!='0':issues.append(role.upper()+'_NONZERO_OR_FORCED_EXIT')
    streams={};snapshot_available=False
    try:
        snapshot=load(data/'redis-after-md-stop.json')
        need(isinstance(snapshot,dict) and isinstance(snapshot.get('streams'),dict)
            and type(snapshot.get('captured_at_ms')) is int,'SNAPSHOT_UNAVAILABLE')
        streams=snapshot['streams'];snapshot_available=True
    except Exception:issues+=['FINAL_REDIS_SNAPSHOT_UNAVAILABLE','SNAPSHOT_UNAVAILABLE']
    launch=load(data/'start-md.json') if (data/'start-md.json').exists() else {}
    actual_start=launch.get('at_ms');start_state=launch.get('state',{});pid=int(start_state.get('ExecMainPID','0'))
    if not launch.get('qualification_eligible') or actual_start is None or not t['start_ms']<=actual_start<t['start_before_ms']:
        issues.append('START_ELIGIBILITY_NOT_PROVEN');actual_start=None
    actual_end=int(states['md']['ExecMainExitTimestampMonotonic'])//1000+t['wall_mono_offset_ms'] if 'md' in evidence else None
    inv_start=int(start_state.get('ExecMainStartTimestampMonotonic','0'))//1000+t['wall_mono_offset_ms']
    if actual_end is None:issues.append('LOG_EXIT_BOUND_UNPROVEN')
    elif start_state.get('InvocationID')!=states['md'].get('InvocationID') or any(r['pid']!=pid or not inv_start-100<=r['at_ms']<=actual_end+100 for r in events):
        issues.append('LOG_INVOCATION_OR_TIME_MISMATCH')
    lanes={}
    for i in ['imoexf','usdrubf','riz6']:
        rows=[r for r in events if r['instrument']==i];counts=Counter(r['event'] for r in rows)
        generations=sorted({r['details']['auth_generation'] for r in rows if r['event']=='AUTH_READY'})
        payloads={}
        for suffix in ['m1','m10','sessions']:
            key='finam_md_v1:'+RUN+':'+i+':'+suffix
            try:payloads[suffix]=[decode(fields['payload']) for _,fields in streams.get(key,[])]
            except Exception:issues.append(i+'_RETAINED_PAYLOAD_INVALID');payloads[suffix]=[]
        ws_all=[r for r in payloads['m1'] if r.get('source')=='ws_observed']
        interval_proven=actual_start is not None and actual_end is not None
        ws=[r for r in ws_all if interval_proven and actual_start<=r.get('open_ms',-1)<r.get('close_ms',-1)<=actual_end
            and actual_start<=r.get('received_at_ms',-1)<=r.get('finalized_at_ms',-1)<=actual_end]
        rest=[r for r in payloads['m1'] if r.get('source')=='rest_recovery']
        slots=payloads['m10'];live=[s for s in slots if interval_proven and actual_start<=s['open_ms']<s.get('close_ms',-1)<=actual_end
            and actual_start<=s.get('checked_at_ms',-1)<=actual_end]
        ws_slots=[s for s in live if s.get('proof',{}).get('kind')=='ws']
        rest_slots=[s for s in live if s.get('proof',{}).get('kind')=='rest']
        m10_holds=[r for r in rows if r['event'] in ['SOURCE_HOLD','EOD_INVENTORY_CONFLICT'] and r.get('timeframe_seconds')==600]
        m1_hold=any(r['event']=='SOURCE_HOLD' and r.get('timeframe_seconds')!=600 for r in rows)
        healthy=all(counts[e]>0 for e in ['HANDSHAKE','SUBSCRIBE_SENT','BARS_SUBSCRIPTION_BOUND','BARS_RECEIVED','READY','STOPPED']) and bool(ws) and not m1_hold and counts['SECURITY_HOLD']==0
        if not healthy:issues.append(i+'_M1_QUALIFICATION_INCOMPLETE')
        expiries=[r['details']['expires_at_ms'] for r in rows if r['event']=='AUTH_READY' and r['details'].get('expires_at_ms')]
        due=bool(actual_end is not None and expiries and min(expiries)-120000<actual_end)
        rotation='OBSERVED' if len(generations)>=2 else 'UNPROVEN_EXIT_BOUND' if actual_end is None else 'EXPECTED_NOT_OBSERVED' if due else 'NOT_EXERCISED'
        if rotation=='EXPECTED_NOT_OBSERVED':issues.append(i+'_DUE_AUTH_ROTATION_NOT_OBSERVED')
        if m10_holds or not live:issues.append(i+'_M10_IN_WINDOW_NOT_PROVEN')
        lanes[i]=dict(events=dict(counts),observed_interval_proven=interval_proven,m1_ws_retained=len(ws_all),
            m1_ws_observed=len(ws) if interval_proven else None,m1_ws_boundary_or_context=len(ws_all)-len(ws) if interval_proven else None,
            m1_rest_context=len(rest),m10_slots=len(slots),m10_empty_slots=sum(s.get('bar') is None for s in slots),
            m10_ws_after_start=len(ws_slots) if interval_proven else None,m10_timely_rest=len(rest_slots) if interval_proven else None,
            m10_timely_empty=sum(s.get('bar') is None for s in live) if interval_proven else None,
            m10_before_start_context=sum(actual_start is None or s['open_ms']<actual_start for s in slots),
            auth_generations=generations,real_rotation_observed=len(generations)>=2,auth_rotation=rotation,
            **stages(rows,ws),forced_reconnect_performed=False,
            publication_clocks=[r['details'] for r in rows if r['event']=='BAR_PUBLISHED'],
            m1_observed_qualification=healthy,m10_hold=bool(m10_holds))
        if not snapshot_available:
            # Missing/corrupt evidence is unknown, not observed zero. Keep
            # lifecycle/auth/exit facts; it still cannot establish MD credit.
            for key in ['m1_ws_retained','m1_ws_observed','m1_ws_boundary_or_context','m1_rest_context',
                        'm10_slots','m10_empty_slots','m10_ws_after_start','m10_timely_rest','m10_timely_empty','m10_before_start_context']:
                lanes[i][key]=None
            lanes[i].update(unavailable_inventory_stages(rows))
    from soak_analysis import evaluate
    phases=evaluate(data,t,events,streams,actual_start,actual_end)
    issues+=phases['issues']
    return dict(schema='finam.md.overnight-result.v1',run_id=RUN,status='MD_OVERNIGHT_SOAK_OBSERVED' if not issues else 'HOLD_OR_PARTIAL',
        issues=sorted(set(issues)),instruments=lanes,source_commit=COMMIT,elf_sha256=ELF,source_execution_only=True,
        model_readiness=False,full_day_credit=False,alor_parity=False,orders=False,
        hard_deadline_proven=closed and mapping_ok and all(proven.values()) and all(0<int(s['ExecMainExitTimestampMonotonic'])<=deadline for s in states.values())
            and not any('FORCED' in s or 'AMBIGUOUS' in s or 'LOGGING' in s for s in issues),
        subtree_predeadline_proofs=proven,protected_equal=protected_equal,raw_manager_states=raw_states,
        exit_facts={r:s if r in evidence else None for r,s in states.items()},exit_evidence_errors=exit_errors,
        phase_observations=phases,export_complete=phases['export_complete'],captured_at_ms=now(),timing=t,
        outcome_axes=outcome_axes(closed,mapping_ok,proven,states,deadline,safe))
