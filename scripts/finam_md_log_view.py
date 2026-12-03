#!/usr/bin/env python3
"""Allowlisted human view of MD-only lifecycle JSONL; no provider free text."""
import argparse,json,sys
from collections import deque
from datetime import datetime
from zoneinfo import ZoneInfo
EVENTS=set('START REDIS_CONNECTED CHECKPOINT_LOADED AUTH_READY WS_CONNECTING WS_CONNECTED HANDSHAKE SUBSCRIBE_SENT BARS_SUBSCRIPTION_BOUND BARS_RECEIVED RESYNC_STARTED RESYNC_COMPLETED READY BAR_PUBLISHED DUPLICATE_SUPPRESSED REVISION_OBSERVED TRANSPORT_LOST BACKOFF HEARTBEAT STOPPED SECURITY_HOLD SOURCE_HOLD CALENDAR_READY SESSION_STARTED M10_PUBLISHED M10_EMPTY_CONFIRMED EOD_ACCOUNTED M10_RECOVERING LATE_BAR_OBSERVED EOD_INVENTORY_CONFLICT TRANSPORT_OBSERVING'.split())
EVENTS.update(('CANDIDATE_DIVERGED','PROTOCOL_REJECTED','PROTOCOL_CONTROL','PUBLICATION_VETO'))
EVENTS.add('REST_RESYNC_REJECTED')
REASONS=set('CONFIG INPUT_FILE CLOCK AUTH_UNAVAILABLE AUTH_BINDING AUTH_LIFETIME CONNECT READ SEND CLOSED HEARTBEAT SUBSCRIBE_TIMEOUT PROTOCOL BACKPRESSURE REDIS_UNAVAILABLE CANONICAL_INTEGRITY NUMERIC RANGE RECOVERY_EXHAUSTED LOG_WRITE STOPPED CALENDAR INVENTORY_CHANGED PROJECTION_CHANGED'.split())
REASONS.add('CANDIDATE_INPUTS_CHANGED')
REASONS.update(('CALENDAR_VETO','LIFECYCLE_HOLD','CAPACITY'))
CANDIDATE_STAGES={'INVENTORY_REREAD','COVERAGE_REREAD','REST_MISSING_KNOWN'}
PROTOCOL_STAGES={'ENVELOPE','CONTROL','IDENTITY','PAYLOAD','MAPPER','PUMP'}
PROTOCOL_REASONS=set('TOO_LARGE STRICT_JSON ENVELOPE_SHAPE BROKER_ERROR REPEATED_HANDSHAKE UNEXPECTED_ENVELOPE MISSING_BINDING FOREIGN_BINDING MISSING_PAYLOAD FOREIGN_SYMBOL TIMEFRAME BARS_SHAPE SNAPSHOT_FLAG MAPPER_DTO NUMERIC RANGE MAPPED_EVENT MESSAGE_KIND SESSION_CLOSED'.split())
REST_FETCH_REASONS=set('MISSING_TOKEN REQUEST_PREFLIGHT REQUEST_PARTS ROUTE CLOCK TIMEOUT CONNECT UNKNOWN_TRANSPORT BODY_READ HTTP_STATUS BODY_LIMIT BODY_LENGTH BODY_DECODE DEADLINE'.split())
REST_SNAPSHOT_REASONS=set('IDENTITY RANGE TRANSPORT BODY FRESHNESS BAR CONFLICT EMPTY_BUCKET SELECTION_MISMATCH'.split())
def render(v,tz):
    if v.get('schema')!='finam.md.lifecycle.v1' or v.get('event') not in EVENTS or v.get('instrument') not in ('imoexf','usdrubf','riz6'):return None
    at=v.get('at_ms');generation=v.get('connection_generation')
    if type(at) is not int or type(generation) is not int:return None
    stamp=datetime.fromtimestamp(at/1000,tz).strftime('%d.%m %H:%M:%S.%f')[:-3]
    fields=[stamp,v['instrument'].upper()]
    for k in ('pid','sequence'):
        if type(v.get(k)) is int:fields.append(k+'='+str(v[k]))
    fields.extend(['gen='+str(generation),v['event']])
    instance=v.get('instance_id')
    if isinstance(instance,str) and len(instance)==64 and all(c in '0123456789abcdef' for c in instance):fields.append('instance='+instance)
    if type(v.get('timeframe_seconds')) is int:fields.append('tf='+str(v['timeframe_seconds']))
    details=v.get('details',{})
    if not isinstance(details,dict):return None
    if details.get('reason') in REASONS:fields.append('reason='+details['reason'])
    for k in ('rows','cursor_open_ms','last_open_ms','delay_ms','auth_generation','history_snapshot_rows','empty_slots','session_start_ms','confirmed_at_ms'):
        if type(details.get(k)) is int:fields.append(k+'='+str(details[k]))
    if type(details.get('fresh_bar_observed')) is bool:fields.append('fresh_bar='+str(details['fresh_bar_observed']).lower())
    if type(details.get('full_day_attested')) is bool:fields.append('full_day_attested='+str(details['full_day_attested']).lower())
    if details.get('candidate_stage') in CANDIDATE_STAGES:fields.append('candidate_stage='+details['candidate_stage'])
    protocol=details.get('protocol')
    if isinstance(protocol,dict):
        for key,allowed in [('stage',PROTOCOL_STAGES),('reason',PROTOCOL_REASONS),('frame_kind',{'TEXT','BINARY','OTHER'})]:
            if protocol.get(key) in allowed:fields.append('protocol_'+key+'='+protocol[key])
        if type(protocol.get('frame_bytes')) is int and 0<=protocol['frame_bytes']<=262144:fields.append('frame_bytes='+str(protocol['frame_bytes']))
        for key in ('binding_matches','symbol_matches','retryable'):
            if type(protocol.get(key)) is bool:fields.append(key+'='+str(protocol[key]).lower())
    rest=details.get('rest_resync')
    if isinstance(rest,dict) and rest.get('instrument')==v['instrument']:
        if rest.get('stage') in {'FETCH','ADMISSION','INVENTORY'}:fields.append('rest_stage='+rest['stage'])
        reason=rest.get('reason')
        if isinstance(reason,dict):
            for key,allowed in [('FETCH',REST_FETCH_REASONS),('SNAPSHOT',REST_SNAPSHOT_REASONS)]:
                if isinstance(reason.get(key),str) and reason[key] in allowed:fields.append('rest_reason='+key+':'+reason[key])
        elif isinstance(reason,str) and reason in {'MISSING_PART','KNOWN_M1_MISSING'}:fields.append('rest_reason='+reason)
        if rest.get('fetch_failure') in {'Timeout','Unavailable','Authentication','Integrity','Unknown'}:fields.append('fetch_failure='+rest['fetch_failure'])
        for key in ('connection_generation','auth_generation','attempt_in_resync','request_start_ms','request_end_ms','part_count'):
            if type(rest.get(key)) is int and 0<=rest[key]<=9223372036854775807:fields.append('rest_'+key+'='+str(rest[key]))
        if type(rest.get('retryable')) is bool:fields.append('rest_retryable='+str(rest['retryable']).lower())
        meta=rest.get('metadata')
        if isinstance(meta,dict):
            for key in ('requested_at_ms','observed_at_ms','http_status','declared_body_bytes','observed_body_bytes'):
                if type(meta.get(key)) is int and 0<=meta[key]<=18446744073709551615:fields.append('rest_'+key+'='+str(meta[key]))
            if type(meta.get('transport_complete')) is bool:fields.append('rest_transport_complete='+str(meta['transport_complete']).lower())
            sha=meta.get('response_sha256')
            if isinstance(sha,str) and len(sha)==64 and all(c in '0123456789abcdef' for c in sha):fields.append('rest_response_sha256='+sha)
    return ' | '.join(fields)
def main():
    p=argparse.ArgumentParser();p.add_argument('file',nargs='?',default='-');p.add_argument('--tail',type=int,default=60);p.add_argument('--stream',action='store_true',help='Print incoming lines immediately, e.g. from a live stdin pipe; does not tail a file.');p.add_argument('--timezone',default='Europe/Moscow');a=p.parse_args()
    if not 1<=a.tail<=10000:p.error('--tail must be 1..10000')
    stream=sys.stdin if a.file=='-' else open(a.file,encoding='utf-8');rows=deque(maxlen=a.tail);tz=ZoneInfo(a.timezone)
    try:
        for line in stream:
            if len(line)>16384:continue
            try:text=render(json.loads(line),tz)
            except (ValueError,TypeError,AttributeError,OverflowError,OSError):continue
            if text:
                if a.stream:print(text,flush=True)
                else:rows.append(text)
    finally:
        if stream is not sys.stdin:stream.close()
    if not a.stream:print('\n'.join(rows))
if __name__=='__main__':main()
