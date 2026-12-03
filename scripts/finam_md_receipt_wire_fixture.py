"""Offline cross-check of an actual Rust/Redis synthetic receipt, never live IO."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile

def verify(fixture,root):
    path=root/'deploy/finam-md-gateway/continuous-v1/consumer_binding_fixtures.py'
    spec=importlib.util.spec_from_file_location('offline_receipt_contract',path)
    m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
    ack=fixture['ack'];raw=fixture['receipt_payload'];body=m.strict(raw)
    assert body==ack['receipt'] and hashlib.sha256(raw.encode()).hexdigest()==ack['receipt_sha256']
    p=m.strict(fixture['plan_payload']);plan_hash=hashlib.sha256(fixture['plan_payload'].encode()).hexdigest()
    assert body['plan_sha256']==plan_hash and p['labels'][body['plan_index']]==body['open_ms']
    rows={}
    for row_id,fields in fixture['canonical'][body['canonical_stream']]:
        fields=dict(zip(fields[::2],fields[1::2]));slot=m.strict(fields['payload'])
        if row_id==body['canonical_id']:
            assert fields['values_sha256']==body['values_sha256'] and hashlib.sha256(fields['payload'].encode()).hexdigest()==body['payload_sha256']
        rows[slot['open_ms']]=dict(open_ms=slot['open_ms'],close_ms=slot['close_ms'],plan_sha256=slot['plan_sha256'],
            instrument=slot['instrument'],kind='bar' if slot['bar'] is not None else 'confirmed-empty',
            values_sha256=fields['values_sha256'],payload_sha256=hashlib.sha256(fields['payload'].encode()).hexdigest(),
            close=slot['bar']['close'] if slot['bar'] else None)
    plan={k:body[k] for k in ('dataset','binding','nonce','instrument','plan_sha256','canonical_stream')};plan['labels']=p['labels']
    identity=dict(plan);del identity['labels'];identity.update(model='offline-rust-wire-v1',params_sha256='fixture-only',mapping_sha256='fixture-only',session_rules_sha256='fixture-only',profile='weekday-only',consumer_live_from_open_ms=p['labels'][0])
    with tempfile.TemporaryDirectory(prefix='finam-receipt-wire-fixture-') as temp:
        checkpoint=m.Checkpoint(Path(temp)/'state.json',identity,p['labels'],initialize=True);consumer=m.ConsumerFixture(checkpoint,plan)
        consumer.notify(dict(receipt=body,receipt_payload=raw,body_sha256=ack['receipt_sha256'],arrival_id=ack['receipt_id'],
            persistence_acknowledged_at_ms=ack['persistence_acknowledged_at_ms'],actual_available_at_ms=ack['persistence_acknowledged_at_ms'],
            verified_persistence_fixture_witness=True))
        result=consumer.step(rows,lambda:ack['persistence_acknowledged_at_ms']+1)
        assert result=='WARMUP_REPLAY_CONTEXT_ONLY' and checkpoint.read()['model_state']['live_admissions']==0
    return dict(status='PASS_EXACT_RUST_JSON_BYTES_AND_OFFLINE_CONTEXT_BINDING',disposition=result,
        live_credit=False,canonical_validation_authority='Rust Store/Plan fixture; Python is not a production canonical validator',
        operational_reader=False,provider_calls=False,VPS=False)

def main():
    p=argparse.ArgumentParser();p.add_argument('fixture',type=Path);p.add_argument('--source',type=Path,default=Path(__file__).resolve().parents[1]);a=p.parse_args()
    print(json.dumps(verify(json.loads(a.fixture.read_bytes()),a.source),sort_keys=True,indent=2))
if __name__=='__main__':main()
