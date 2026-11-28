"""Pure pinned-declaration tests. CONFIRMED receipts here are SYNTHETIC ONLY."""
import copy,hashlib,json,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
import common as c,official_calendar as oc,md_operator as op,operator_chain as chain

class OfficialVeto(unittest.TestCase):
    def config(self,first='2026-11-30'):
        p=copy.deepcopy(c.contract());p.update(template_only=False,execution_dates_configured=True,
            start_corridor_begin=first+'T12:00:00Z',start_corridor_end=first+'T14:00:00Z',duration_seconds=79200)
        return p
    def declaration(self):return c.load(c.B/'official-calendar-veto.json')
    def check(self,p,v,at='2026-11-30T12:00:00Z'):
        with tempfile.TemporaryDirectory() as directory:
            raw=c.enc(v);root=Path(directory);(root/'official-calendar-veto.json').write_bytes(raw)
            p=copy.deepcopy(p);p['official_calendar_veto']=dict(file='official-calendar-veto.json',sha256=hashlib.sha256(raw).hexdigest())
            return oc.require_allowed(p,c.ms(at),root)
    def confirmed_fixture(self):
        value=self.declaration()
        value['production_resumption']=dict(status='CONFIRMED',checked_at='2026-11-30T11:55:00Z',
            production_available_at='2026-11-30T04:00:00Z',official_evidence_url='https://www.moex.com/SYNTHETIC_TEST_NOT_A_REAL_NOTICE',
            valid_until='2026-11-30T14:01:00Z',market_scope='MOEX_DERIVATIVES',covered_dates=['2026-11-30','2026-12-01'])
        return value
    def test_28_29_positive_broker_date_cannot_override_official_veto(self):
        # Synthetic positive broker Schedule; official gate intentionally never
        # consumes broker approval as evidence of real production trading.
        for day in ['2026-11-28','2026-11-29']:
            broker=dict(symbol='IMOEXF@RTSX',sessions=[dict(type='CORE_TRADING',interval=dict(start_time=day+'T07:00:00Z',end_time=day+'T16:00:00Z'))])
            self.assertEqual(broker['sessions'][0]['type'],'CORE_TRADING')
            with self.subTest(day=day),self.assertRaisesRegex(oc.CalendarHold,'CALENDAR_CONFLICT'):
                self.check(self.config(day),self.declaration(),day+'T12:00:00Z')
    def test_cancelled_end_day_vetoes_window_not_only_start(self):
        with self.assertRaisesRegex(oc.CalendarHold,'CALENDAR_CONFLICT'):
            self.check(self.config('2026-11-27'),self.declaration(),'2026-11-28T12:00:00Z')
    def test_actual_future_declaration_stays_pending(self):
        with self.assertRaisesRegex(oc.CalendarHold,'OFFICIAL_RESUMPTION_UNCONFIRMED'):self.check(self.config(),self.declaration())
    def test_clearance_positive_control_is_explicitly_synthetic(self):
        out=self.check(self.config(),self.confirmed_fixture())
        self.assertEqual(out['covered_dates'],['2026-11-30','2026-12-01']);self.assertFalse(out['operator_authority']);self.assertEqual(out['network_calls'],0)
    def test_clearance_cannot_override_new_closure(self):
        v=self.confirmed_fixture();v['notices'][0]['forbidden_production_dates'].append('2026-12-01')
        with self.assertRaisesRegex(oc.CalendarHold,'CALENDAR_CONFLICT:2026-12-01'):self.check(self.config(),v)
    def test_wrong_scope_domain_day_or_expired_clearance_refused(self):
        for edit in [dict(market_scope='MOEX_EQUITIES'),dict(official_evidence_url='https://example.com/not-moex'),
                     dict(covered_dates=['2026-11-30']),dict(checked_at='2026-11-28T12:00:00Z'),dict(valid_until='2026-11-30T11:59:59Z')]:
            value=self.confirmed_fixture();value['production_resumption'].update(edit)
            with self.subTest(edit=edit),self.assertRaises(oc.CalendarHold):self.check(self.config(),value)
    def test_changed_or_missing_pin_refused(self):
        config=self.config();config.pop('official_calendar_veto')
        with self.assertRaises(oc.CalendarHold):oc.require_allowed(config,c.ms('2026-11-30T12:00:00Z'),c.B)
        config=self.config();config['official_calendar_veto']['sha256']='0'*64
        with self.assertRaisesRegex(oc.CalendarHold,'OFFICIAL_CALENDAR_PIN'):oc.require_allowed(config,c.ms('2026-11-30T12:00:00Z'),c.B)
    def test_direct_source_entrypoints_veto_before_authority_provider_or_mutation(self):
        config=self.config()
        for action in ['install','arm','prepare']:
            with self.subTest(action=action),patch.object(op,'B',c.B),patch.object(op,'INSTALL',c.B),\
                 patch.object(op,'contract',return_value=config),patch.object(op,'now',return_value=c.ms('2026-11-30T12:00:00Z')),\
                 patch.object(op,'authority') as auth,patch.object(op,'cmd') as manager,patch.object(op,'save') as save,patch.object(op,'prepare_inputs') as provider:
                with self.assertRaisesRegex(oc.CalendarHold,'UNCONFIRMED'):getattr(op,action)()
                auth.assert_not_called();manager.assert_not_called();save.assert_not_called();provider.assert_not_called()
    def test_public_chain_refuses_pending_before_source_install_or_arm(self):
        config=self.config()
        with patch.object(c,'B',c.INSTALL),patch.object(c,'contract',return_value=config),patch.object(c,'now',return_value=c.ms('2026-11-30T12:00:00Z')),\
             patch.object(chain.op,'require_official_calendar',side_effect=lambda p,at:oc.require_allowed(p,at,Path(__file__).parent)),\
             patch.object(chain.op,'install') as install,patch.object(chain.op,'arm') as arm,patch.object(c,'cmd') as manager:
            for action in [chain.install,chain.arm]:
                with self.assertRaisesRegex(oc.CalendarHold,'UNCONFIRMED'):action()
            install.assert_not_called();arm.assert_not_called();manager.assert_not_called()

if __name__=='__main__':unittest.main()
