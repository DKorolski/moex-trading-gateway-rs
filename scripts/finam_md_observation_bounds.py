"""Describe requested versus actual journal boundaries without deleting overflow.

Offline only: input is saved observation JSONL; never connects to VPS or moves a
cursor. Actual realtime and event timestamps are intentionally separate facts.
"""
import argparse
import hashlib
import json
from pathlib import Path

def describe(records,requested_cutoff_ms,next_cursors):
    events=[];journal=[];cursor_by_namespace={}
    for frame in records:
        if frame.get('stage')!='JOURNAL_SLICE':continue
        d=frame['data'];namespace=d['namespace']
        for line in d['chunk']['command']['stdout'].splitlines():
            if not line.strip():continue
            row=json.loads(line);realtime=int(row['__REALTIME_TIMESTAMP']);cursor_by_namespace[namespace]=row['__CURSOR']
            item=dict(namespace=namespace,cursor=row['__CURSOR'],journal_realtime_us=realtime,
                raw_original=line,after_requested_cutoff=realtime>requested_cutoff_ms*1000)
            journal.append(item);message=row.get('MESSAGE','')
            if isinstance(message,str) and message.startswith('{'):
                event=json.loads(message)
                if event.get('schema')=='finam.md.lifecycle.v1':
                    events.append(dict(instrument=event['instrument'],sequence=event['sequence'],event=event['event'],
                        at_ms=event['at_ms'],cursor=row['__CURSOR'],journal_realtime_us=realtime))
    for namespace,cursor in cursor_by_namespace.items():
        if next_cursors[namespace]!=cursor:raise ValueError('saved end cursor must remain the actual collected cursor')
    overflow=[e for e in events if e['at_ms']>requested_cutoff_ms]
    return dict(schema='finam.md.observation-boundaries.v2',requested_cutoff_ms=requested_cutoff_ms,
        actual_last_collected_event_ms=max((e['at_ms'] for e in events),default=None),
        actual_last_collected_journal_realtime_us=max((e['journal_realtime_us'] for e in journal),default=None),
        collected_events=len(events),events_at_or_before_requested_cutoff=len(events)-len(overflow),
        events_after_requested_cutoff=overflow,
        journal_records_after_requested_cutoff=[r for r in journal if r['after_requested_cutoff']],
        next_cursors=next_cursors,raw_evidence_changed=False,cursor_rolled_back=False,
        overflow_disposition='RETAINED_ALREADY_COLLECTED_DO_NOT_READ_OR_COUNT_TWICE')
def main():
    p=argparse.ArgumentParser();p.add_argument('--raw',type=Path,required=True);p.add_argument('--observation',type=Path,required=True);a=p.parse_args()
    raw=a.raw.read_bytes();result=json.loads(a.observation.read_bytes())['data'];bounds=result['journal_bounds']
    value=describe([json.loads(s) for s in raw.splitlines() if s.strip()],bounds.get('requested_cutoff_ms',bounds.get('through_ms')),bounds['next_cursors'])
    value['original_raw_sha256']=hashlib.sha256(raw).hexdigest()
    print(json.dumps(value,ensure_ascii=False,sort_keys=True,indent=2))
if __name__=='__main__':main()
