"""Diagnostic stages only; transport loss is not proof of recovery."""
def stages(rows,ws):
    retained={(r.get('open_ms'),r.get('connection_generation')):r for r in ws}
    cycles=[];current=None
    for row in sorted(rows,key=lambda r:r['sequence']):
        event=row['event'];g=row.get('connection_generation',0);d=row.get('details',{})
        if event=='TRANSPORT_LOST':
            current=dict(loss_generation=g,loss_at_ms=row['at_ms'],attempt=False,rebound_generation=None,
                ready=False,resynced=False,canonical_progress=False,recovered=False)
            cycles.append(current);continue
        if current is None or g<=current['loss_generation']:continue
        if event in ['WS_CONNECTING','HANDSHAKE','SUBSCRIBE_SENT']:current['attempt']=True
        if event=='BARS_SUBSCRIPTION_BOUND':
            current.update(rebound_generation=g,ready=False,resynced=False,canonical_progress=False,recovered=False)
        if g!=current['rebound_generation']:continue
        if event=='RESYNC_COMPLETED':current['resynced']=True
        if event=='READY' and current['resynced']:current['ready']=True
        record=retained.get((d.get('last_open_ms'),g))
        if event=='BAR_PUBLISHED' and current['ready'] and row.get('timeframe_seconds')==60 and record is not None and d.get('confirmed_at_ms') is not None \
            and d['confirmed_at_ms']>=record['finalized_at_ms'] and row['at_ms']>=d['confirmed_at_ms']:
            current['canonical_progress']=True
        current['recovered']=current['attempt'] and current['ready'] and current['canonical_progress']
    exercised=bool(cycles);recovered=bool(cycles and cycles[-1]['recovered'])
    return dict(transport_loss='OBSERVED' if exercised else 'NOT_EXERCISED',
        reconnect_attempt='OBSERVED' if any(c['attempt'] for c in cycles) else 'NOT_EXERCISED',
        subscription_rebound='OBSERVED' if any(c['rebound_generation'] is not None for c in cycles) else 'NOT_EXERCISED',
        ready_after_loss='OBSERVED' if any(c['ready'] for c in cycles) else 'NOT_EXERCISED',
        canonical_progress_after_loss='OBSERVED' if any(c['canonical_progress'] for c in cycles) else 'NOT_EXERCISED',
        reconnect='RECOVERY_OBSERVED' if recovered else 'LOSS_WITHOUT_CONFIRMED_RECOVERY' if exercised else 'NOT_EXERCISED',
        reconnect_observed=recovered,recovered_cycles=sum(c['recovered'] for c in cycles),recovery_cycles=cycles)
