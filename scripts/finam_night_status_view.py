"""OBS-2 offline view of supplied observations, never a polling/deployment tool.

Inputs: JSON returned by MD inspect; last consumer status JSON; explicit checked
consumer process identity fact. No Redis/SSH/API calls and no state mutations.
"""
import argparse,json

def view(md,consumer,consumer_process_alive,observed_at_ms):
    lines=md.get('lines',{});line=lines.get('imoexf:60',{});m10=lines.get('imoexf:600')
    fresh=lambda value:isinstance(value,int) and 0<=observed_at_ms-value<=10000
    reported=consumer.get('readiness')=='REFERENCE_CAUGHT_UP_TO_RETAINED'
    caught=reported and consumer_process_alive is True and fresh(consumer.get('polled_at_ms'))
    process=md.get('process_alive') is True and md.get('status_fresh') is True and fresh(md.get('at_ms'))
    holds=md.get('holds',{})
    m1_ready=process and line.get('market_ready') is True and not any(k in holds for k in ('global','imoexf:60'))
    m10_holds=[k for k in ('global','imoexf:600') if k in holds]
    if not isinstance(m10,dict):m10_status='NOT_OBSERVED'
    elif m10.get('phase')=='HOLD' or m10_holds:m10_status='HOLD'
    elif not process:m10_status='UNKNOWN'
    elif m10.get('accounting_status')=='CURRENT' and m10.get('canonical_accounting_current') is True:m10_status='CURRENT'
    elif m10.get('accounting_status')=='DUE':m10_status='DUE'
    else:m10_status='UNKNOWN'
    m10_current=m10_status=='CURRENT'
    ready=m1_ready and m10_current
    return dict(schema='finam.night.observation.v1',source_process_alive=md.get('process_alive'),
        source_process_health=md.get('process_health','NOT_OBSERVED'),
        source_phase=line.get('phase','NOT_OBSERVED'),source_availability=line.get('availability'),
        source_m1_market_ready=m1_ready,source_m10_accounting_current=m10_current,
        source_m10_status=m10_status,source_m10_holds=m10_holds,
        source_m10_frontier={k:m10.get(k) for k in ('plan_day_ms','plan_sha256','accounted_slots','next_due_at_ms')} if isinstance(m10,dict) else None,
        source_market_ready=ready,consumer_process_alive=consumer_process_alive,
        observed_at_ms=observed_at_ms,reference_last_reported_caught_up=reported,
        reference_caught_up_to_retained=caught,consumer_generation=consumer.get('generation'),
        consumer_model_day=consumer.get('day'),consumer_retained_cursor=consumer.get('model_slots'),
        consumer_source_last_close_ms=consumer.get('source_last_close_ms'),
        consumer_poll_at_ms=consumer.get('polled_at_ms'),
        summary='SOURCE_READY_REFERENCE_CAUGHT_UP' if ready and caught and consumer_process_alive else
            'REFERENCE_CAUGHT_UP_SOURCE_NOT_READY' if caught and not ready else 'NOT_FULLY_OBSERVED',
        live_credit=False,orders=False)

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('md');p.add_argument('consumer')
    p.add_argument('--consumer-process-alive',choices=('yes','no','unknown'),default='unknown');p.add_argument('--observed-at-ms',type=int,required=True);a=p.parse_args()
    with open(a.md) as f:md=json.load(f)
    with open(a.consumer) as f:consumer=json.load(f)
    alive={'yes':True,'no':False,'unknown':None}[a.consumer_process_alive]
    print(json.dumps(view(md,consumer,alive,a.observed_at_ms),ensure_ascii=False,indent=2))
if __name__=='__main__':main()
