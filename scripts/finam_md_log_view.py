#!/usr/bin/env python3
"""Allowlisted human view of MD-only lifecycle JSONL; no provider free text."""
import argparse,json,sys
from collections import deque
from datetime import datetime
from zoneinfo import ZoneInfo
EVENTS=set('START REDIS_CONNECTED CHECKPOINT_LOADED AUTH_READY WS_CONNECTING WS_CONNECTED HANDSHAKE SUBSCRIBE_SENT BARS_SUBSCRIPTION_BOUND BARS_RECEIVED RESYNC_STARTED RESYNC_COMPLETED READY BAR_PUBLISHED DUPLICATE_SUPPRESSED REVISION_OBSERVED TRANSPORT_LOST BACKOFF HEARTBEAT STOPPED SECURITY_HOLD SOURCE_HOLD CALENDAR_READY SESSION_STARTED M10_PUBLISHED M10_EMPTY_CONFIRMED EOD_ACCOUNTED M10_RECOVERING LATE_BAR_OBSERVED EOD_INVENTORY_CONFLICT TRANSPORT_OBSERVING'.split())
REASONS=set('CONFIG INPUT_FILE CLOCK AUTH_UNAVAILABLE AUTH_BINDING AUTH_LIFETIME CONNECT READ SEND CLOSED HEARTBEAT SUBSCRIBE_TIMEOUT PROTOCOL BACKPRESSURE REDIS_UNAVAILABLE CANONICAL_INTEGRITY NUMERIC RANGE RECOVERY_EXHAUSTED LOG_WRITE STOPPED CALENDAR INVENTORY_CHANGED PROJECTION_CHANGED'.split())
def render(v,tz):
    if v.get('schema')!='finam.md.lifecycle.v1' or v.get('event') not in EVENTS or v.get('instrument') not in ('imoexf','usdrubf','riz6'):return None
    at=v.get('at_ms');generation=v.get('connection_generation')
    if type(at) is not int or type(generation) is not int:return None
    stamp=datetime.fromtimestamp(at/1000,tz).strftime('%d.%m %H:%M:%S.%f')[:-3]
    fields=[stamp,v['instrument'].upper()]
    for k in ('pid','sequence'):
        if type(v.get(k)) is int:fields.append(k+'='+str(v[k]))
    fields.extend(['gen='+str(generation),v['event']])
    if type(v.get('timeframe_seconds')) is int:fields.append('tf='+str(v['timeframe_seconds']))
    details=v.get('details',{})
    if not isinstance(details,dict):return None
    if details.get('reason') in REASONS:fields.append('reason='+details['reason'])
    for k in ('rows','cursor_open_ms','last_open_ms','delay_ms','auth_generation','history_snapshot_rows','empty_slots','session_start_ms','confirmed_at_ms'):
        if type(details.get(k)) is int:fields.append(k+'='+str(details[k]))
    if type(details.get('fresh_bar_observed')) is bool:fields.append('fresh_bar='+str(details['fresh_bar_observed']).lower())
    if type(details.get('full_day_attested')) is bool:fields.append('full_day_attested='+str(details['full_day_attested']).lower())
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
