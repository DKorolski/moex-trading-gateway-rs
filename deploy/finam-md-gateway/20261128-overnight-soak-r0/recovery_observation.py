"""Diagnostic stages only; transport loss is not proof of recovery."""
def stages(rows,ws):
    retained={(r.get('open_ms'),r.get('connection_generation')):r for r in ws if r.get('source')=='ws_observed'}
    cycles=[];current=None
    for row in sorted(rows,key=lambda r:r['sequence']):
        event=row['event'];g=row.get('connection_generation',0);d=row.get('details',{})
        if event=='TRANSPORT_LOST':
            current=dict(loss_generation=g,loss_at_ms=row['at_ms'],attempts_by_generation={})
            cycles.append(current);continue
        if current is None or g<=current['loss_generation']:continue
        state=current['attempts_by_generation'].setdefault(g,dict(generation=g,attempt=False,bound=False,
            resynced=False,ready=False,canonical_progress=False,recovered=False,milestone_sequences={}))
        milestone=None
        if event in ['WS_CONNECTING','HANDSHAKE','SUBSCRIBE_SENT']:state['attempt']=True;milestone='attempt'
        if event=='BARS_SUBSCRIPTION_BOUND':state['bound']=True;milestone='bound'
        if event=='RESYNC_COMPLETED':state['resynced']=True;milestone='resync'
        # WS pump and REST resync are concurrent. Neither milestone erases the
        # other, but both and an attempt of THIS generation must precede READY.
        if event=='READY' and state['attempt'] and state['bound'] and state['resynced']:state['ready']=True;milestone='ready'
        record=retained.get((d.get('last_open_ms'),g))
        if event=='BAR_PUBLISHED' and state['ready'] and row.get('timeframe_seconds')==60 and record is not None and d.get('confirmed_at_ms') is not None \
            and current['loss_at_ms']<=record.get('received_at_ms',-1)<=record['finalized_at_ms']<=d['confirmed_at_ms']<=row['at_ms']:
            state['canonical_progress']=True;milestone='progress'
        if milestone is not None:state['milestone_sequences'].setdefault(milestone,row['sequence'])
        state['recovered']=state['ready'] and state['canonical_progress']
    for cycle in cycles:
        keyed=cycle.pop('attempts_by_generation');attempts=[keyed[g] for g in sorted(keyed)]
        last=attempts[-1] if attempts else {}
        cycle.update(attempts=attempts,attempt=any(s['attempt'] for s in attempts),
            rebound_generation=last.get('generation') if last.get('bound') else None,
            ready=last.get('ready',False),resynced=last.get('resynced',False),
            canonical_progress=last.get('canonical_progress',False),recovered=last.get('recovered',False))
    exercised=bool(cycles);recovered=bool(cycles and cycles[-1]['recovered'])
    attempts=[s for cycle in cycles for s in cycle['attempts']]
    return dict(transport_loss='OBSERVED' if exercised else 'NOT_EXERCISED',
        reconnect_attempt='OBSERVED' if any(c['attempt'] for c in cycles) else 'NOT_EXERCISED',
        subscription_rebound='OBSERVED' if any(s['bound'] for s in attempts) else 'NOT_EXERCISED',
        resync_after_loss='OBSERVED' if any(s['resynced'] for s in attempts) else 'NOT_EXERCISED',
        ready_after_loss='OBSERVED' if any(s['ready'] for s in attempts) else 'NOT_EXERCISED',
        canonical_progress_after_loss='OBSERVED' if any(s['canonical_progress'] for s in attempts) else 'NOT_EXERCISED',
        reconnect='RECOVERY_OBSERVED' if recovered else 'LOSS_WITHOUT_CONFIRMED_RECOVERY' if exercised else 'NOT_EXERCISED',
        reconnect_observed=recovered,recovered_cycles=sum(c['recovered'] for c in cycles),
        failed_attempts=sum(s['attempt'] and not s['recovered'] for s in attempts),recovery_cycles=cycles)

def unavailable_inventory_stages(rows):
    """Preserve log milestones, but do not turn missing readback into failure."""
    value=stages(rows,[])
    if value['transport_loss']=='OBSERVED':
        value.update(canonical_progress_after_loss='UNPROVEN_SNAPSHOT_UNAVAILABLE',
            reconnect='UNPROVEN_SNAPSHOT_UNAVAILABLE',reconnect_observed=None,recovered_cycles=None,failed_attempts=None)
        for cycle in value['recovery_cycles']:
            cycle.update(canonical_progress=None,recovered=None)
            for attempt in cycle['attempts']:attempt.update(canonical_progress=None,recovered=None)
    return value
