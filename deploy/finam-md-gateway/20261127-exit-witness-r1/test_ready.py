"""Offline ready-phase and truthful recovery labels; no host/provider actions."""
import ast, copy, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
import common as c, readiness as r, recovery_observation as recovery
from test_execution import op

class Ready(unittest.TestCase):
    def setUp(self):
        self.c=c.contract();self.at=c.ms('2026-11-27T07:00:00Z');self.t=c.timing(self.c,self.at)
        self.ready=dict(schema='finam.md.ready-receipt.v1',run_id=c.RUN,boot_id=self.t['boot_id'],
            completed_at_ms=self.at,readonly=True,selected_account_sha256=self.c['selected_account_sha256'],
            binding_sha256=self.c['binding_sha256'],auth_expires_at_ms=self.at+900000,
            clock_uncertainty_ms=20,inputs_validated=True,protected_equal=True)
    def auth(self,sessions=None):
        sources={}
        for name,symbol in dict(imoexf='IMOEXF@RTSX',usdrubf='USDRUBF@RTSX',riz6='RIZ6@RTSX').items():
            rows=sessions or [dict(type='CORE_TRADING',interval=dict(start_time=c.rfc(self.at),end_time=c.rfc(self.at+3600000)))]
            raw=c.enc(dict(symbol=symbol,sessions=rows)).decode()
            sources[name]=dict(status=200,transport_complete=True,received_at_ms=self.at-1000,raw_body=raw,response_sha256=c.sha(raw.encode()))
        return dict(sources=sources)
    def test_previous_date_refused(self):
        with self.assertRaises(c.Hold):c.timing(self.c,c.ms('2026-11-26T20:59:59Z'))
    def test_prepare_local_minute_and_immutable_deadline_geometry(self):
        self.assertEqual(self.t['start_ms']-self.t['prepare_ms'],60000)
        self.assertEqual(self.t['hard_deadline_ms']-self.t['start_ms'],2700000)
        self.assertFalse(self.c['hard_deadline_mutable_after_start'])
    def test_three_trading_lanes_not_production_m10_admission(self):
        coverage=r.trading_window(self.auth(),self.t)
        self.assertEqual(set(coverage),{'imoexf','usdrubf','riz6'})
        self.assertTrue(all(v['canonical_plan_admitted'] is False for v in coverage.values()))
    def test_adjacent_trading_union(self):
        mid=self.at+1200000
        rows=[dict(type='CORE_TRADING',interval=dict(start_time=c.rfc(self.at),end_time=c.rfc(mid))),
              dict(type='LATE_TRADING',interval=dict(start_time=c.rfc(mid),end_time=c.rfc(self.at+3600000)))]
        self.assertEqual(len(r.trading_window(self.auth(rows),self.t)),3)
    def test_closed_clearing_unknown_or_missing_interval_rejected(self):
        for kind in ['CLOSED','CLEARING','UNKNOWN']:
            with self.subTest(kind=kind),self.assertRaises(c.Hold):
                r.trading_window(self.auth([dict(type=kind,interval=dict(start_time=c.rfc(self.at),end_time=c.rfc(self.at+3600000)))]),self.t)
        rows=[dict(type='CORE_TRADING',interval=dict(start_time=c.rfc(self.at),end_time=c.rfc(self.at+600000))),
              dict(type='LATE_TRADING',interval=dict(start_time=c.rfc(self.at+660000),end_time=c.rfc(self.at+3600000)))]
        with self.assertRaises(c.Hold):r.trading_window(self.auth(rows),self.t)
    def test_incomplete_stale_future_wrong_symbol_or_hash_rejected(self):
        for edit in [dict(status=503),dict(transport_complete=False),dict(received_at_ms=self.at-120001),
                     dict(received_at_ms=self.at+1),dict(response_sha256='wrong')]:
            auth=self.auth();auth['sources']['riz6'].update(edit)
            with self.subTest(edit=edit),self.assertRaises(c.Hold):r.trading_window(auth,self.t)
        auth=self.auth();s=auth['sources']['riz6'];s['raw_body']=s['raw_body'].replace('RIZ6@RTSX','OTHER');s['response_sha256']=c.sha(s['raw_body'].encode())
        with self.assertRaises(c.Hold):r.trading_window(auth,self.t)
    def test_ready_valid_through_launch_window(self):
        for at in [self.at,self.t['prepare_ms'],self.t['start_ms'],self.t['start_before_ms']-1]:
            r.validate_ready(self.c,self.ready,self.t,at)
    def test_future_or_stale_ready_rejected(self):
        for at in [self.at-1,self.at+300001]:
            with self.assertRaises(c.Hold):r.validate_ready(self.c,self.ready,self.t,at)
    def test_ready_must_precede_freeze_but_not_by_too_much(self):
        for completed in [self.at+1,self.at-10001]:
            ready=dict(self.ready,completed_at_ms=completed)
            with self.assertRaises(c.Hold):r.validate_ready(self.c,ready,self.t,self.at+1)
    def test_readonly_account_boot_validation_and_expiry_not_weakened(self):
        for edit in [dict(readonly=False),dict(selected_account_sha256='other'),dict(binding_sha256='other'),
                     dict(boot_id='other'),dict(inputs_validated=False),dict(protected_equal=False),
                     dict(clock_uncertainty_ms=101),dict(clock_uncertainty_ms=-1),
                     dict(auth_expires_at_ms=self.at+120000)]:
            with self.subTest(edit=edit),self.assertRaises(c.Hold):r.validate_ready(self.c,dict(self.ready,**edit),self.t,self.at)
    def local(self,root):
        ready=copy.deepcopy(self.ready);inputs={'gateway.private.json':b'fixture','redis.conf':b'config','redis.acl':b'acl'}
        for name,raw in inputs.items():(root/name).write_bytes(raw)
        ready['input_sha256']={n:c.sha(raw) for n,raw in inputs.items()}
        return ready
    def test_local_inputs_receipt_and_boot_rechecked(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);ready=self.local(root);policy=dict(ready_sha256=c.sha(c.enc(ready)))
            with patch.object(r,'TMP',root),patch.object(r,'load',side_effect=lambda p:ready if p.name=='ready.json' else policy),patch.object(r,'boot',return_value=self.t['boot_id']):
                self.assertEqual(r.check_local_ready(self.c,self.t,self.at),ready)
                (root/'redis.acl').write_bytes(b'changed')
                with self.assertRaises(c.Hold):r.check_local_ready(self.c,self.t,self.at)
    def test_ready_receipt_changed_extra_input_or_boot_refused(self):
        for change in ['receipt','extra','boot']:
            with self.subTest(change=change),tempfile.TemporaryDirectory() as d:
                root=Path(d);ready=self.local(root);policy=dict(ready_sha256=c.sha(c.enc(ready)))
                if change=='receipt':policy['ready_sha256']='wrong'
                if change=='extra':ready['input_sha256']['unexpected']='wrong';policy['ready_sha256']=c.sha(c.enc(ready))
                with patch.object(r,'TMP',root),patch.object(r,'load',side_effect=lambda p:ready if p.name=='ready.json' else policy),patch.object(r,'boot',return_value='other' if change=='boot' else self.t['boot_id']):
                    with self.assertRaises(c.Hold):r.check_local_ready(self.c,self.t,self.at)
    def test_freeze_after_slow_readiness_guards_before_prepare_timer(self):
        events=[];clock=[self.at-600000]
        def prepared(_):events.append('ready');clock[0]=self.at;return self.ready,self.auth()
        def timed(contract,at):events.append('freeze');return c.timing(contract,at)
        def command(*args,**kwargs):
            if args[:2]==('systemctl','enable'):events.append(args[-1])
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            with patch.object(op,'B',root),patch.object(op,'INSTALL',root),patch.object(op,'DATA',root),patch.object(op,'TMP',root/'not-created'),\
                 patch.object(op,'authority',return_value='pin'),patch.object(op,'load',return_value=dict(manifest_sha256='pin')),\
                 patch.object(op,'save'),patch.object(op,'state',return_value=dict(ExecMainPID='0')),patch.object(op,'terminal',return_value=True),\
                 patch.object(op,'prepare_inputs',side_effect=prepared),patch.object(op,'now',side_effect=lambda:clock[0]),\
                 patch.object(op,'timing',side_effect=timed),patch.object(op,'cmd',side_effect=command),\
                 patch.object(op,'verify_guards',return_value={}),patch.object(r,'check_local_ready'):
                op.arm()
        self.assertLess(events.index('ready'),events.index('freeze'))
        enabled=[x for x in events if x.endswith('.timer')]
        self.assertEqual(enabled,[c.unit(role)[:-8]+'.timer' for role in ['stop','emergency','finish','prepare']])
    def test_short_phase_has_no_provider_or_full_probe(self):
        tree=ast.parse(Path(op.__file__).read_text());prepare=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name=='prepare')
        names={n.func.id for n in ast.walk(prepare) if isinstance(n,ast.Call) and isinstance(n.func,ast.Name)}
        self.assertFalse(names&{'host','clock','same_protected','prepare_inputs'})
        self.assertIn('check_local_ready',names);self.assertNotIn('auth_calendar',ast.unparse(prepare))
    def test_failed_readiness_does_not_freeze_or_start(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            with patch.object(op,'B',root),patch.object(op,'INSTALL',root),patch.object(op,'DATA',root),patch.object(op,'TMP',root/'not-created'),\
                 patch.object(op,'authority',return_value='pin'),patch.object(op,'load',return_value=dict(manifest_sha256='pin')),\
                 patch.object(op,'save'),patch.object(op,'state',return_value=dict(ExecMainPID='0')),patch.object(op,'terminal',return_value=True),\
                 patch.object(op,'prepare_inputs',side_effect=c.Hold('FAILED_READY')),patch.object(op,'now',return_value=self.at),\
                 patch.object(op,'timing') as freeze,patch.object(op,'cmd') as command,patch.object(op,'start_own') as start:
                with self.assertRaises(c.Hold):op.arm()
                freeze.assert_not_called();command.assert_not_called();start.assert_not_called()
    def test_failed_local_launch_check_never_starts_redis(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            with patch.object(op,'B',root),patch.object(op,'INSTALL',root),patch.object(op,'DATA',root),\
                 patch.object(op,'authority'),patch.object(op,'load',return_value=self.t),patch.object(op,'save'),\
                 patch.object(op,'now',return_value=self.t['prepare_ms']),patch.object(r,'check_local_ready',side_effect=c.Hold('INPUT_CHANGED')),\
                 patch.object(op,'start_own') as start:
                with self.assertRaises(c.Hold):op.prepare()
                start.assert_not_called()

class Recovery(unittest.TestCase):
    def rows(self,events):
        return [dict(sequence=n+1,event=e,connection_generation=g,at_ms=1000+n*100,timeframe_seconds=tf,
                     details=dict(last_open_ms=0,confirmed_at_ms=1100)) for n,(e,g,tf) in enumerate(events)]
    def ws(self,gen=2):return [dict(open_ms=0,connection_generation=gen,finalized_at_ms=1000)]
    def chain(self):return [('TRANSPORT_LOST',1,60),('WS_CONNECTING',2,60),('BARS_SUBSCRIPTION_BOUND',2,60),('READY',2,60),('BAR_PUBLISHED',2,60)]
    def test_no_loss_not_exercised(self):
        out=recovery.stages(self.rows([('READY',1,60)]),self.ws(1));self.assertEqual(out['reconnect'],'NOT_EXERCISED');self.assertFalse(out['reconnect_observed'])
    def test_transport_loss_alone_not_recovery(self):
        out=recovery.stages(self.rows([('TRANSPORT_LOST',1,60)]),[])
        self.assertEqual(out['transport_loss'],'OBSERVED');self.assertEqual(out['reconnect'],'LOSS_WITHOUT_CONFIRMED_RECOVERY')
    def test_attempt_without_rebound_not_recovered(self):
        out=recovery.stages(self.rows(self.chain()[:2]),[]);self.assertEqual(out['reconnect_attempt'],'OBSERVED');self.assertFalse(out['reconnect_observed'])
    def test_rebound_without_ready_or_progress_not_recovered(self):
        for chain in [self.chain()[:3],self.chain()[:4],self.chain()[:3]+self.chain()[4:]]:
            self.assertFalse(recovery.stages(self.rows(chain),self.ws())['reconnect_observed'])
    def test_matching_generation_and_retained_ws_required(self):
        for ws in [[],self.ws(1),self.ws(3)]:self.assertFalse(recovery.stages(self.rows(self.chain()),ws)['reconnect_observed'])
    def test_m10_publication_cannot_count_as_m1_recovery(self):
        chain=self.chain();chain[-1]=('BAR_PUBLISHED',2,600)
        self.assertFalse(recovery.stages(self.rows(chain),self.ws())['reconnect_observed'])
    def test_success_requires_post_readback_clock(self):
        rows=self.rows(self.chain());rows[-1]['details']['confirmed_at_ms']=999
        self.assertFalse(recovery.stages(rows,self.ws())['reconnect_observed'])
    def test_complete_recovery_and_subsequent_loss(self):
        rows=self.rows(self.chain());out=recovery.stages(rows,self.ws())
        self.assertEqual(out['reconnect'],'RECOVERY_OBSERVED');self.assertEqual(out['recovered_cycles'],1)
        rows=self.rows(self.chain()+[('TRANSPORT_LOST',2,60)])
        out=recovery.stages(rows,self.ws());self.assertFalse(out['reconnect_observed']);self.assertEqual(out['recovered_cycles'],1)

if __name__=='__main__':unittest.main()
