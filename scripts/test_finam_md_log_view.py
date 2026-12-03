import unittest
from zoneinfo import ZoneInfo
from finam_md_log_view import render
class LogView(unittest.TestCase):
    def test_rest_resync_safe_fields_only_and_unknowns_never_echoed(self):
        d=dict(stage='ADMISSION',reason={'SNAPSHOT':'BODY'},instrument='imoexf',auth_generation=16,connection_generation=4,
            attempt_in_resync=1,request_start_ms=1796293200000,request_end_ms=1796293440000,retryable=False,
            metadata=dict(http_status=200,transport_complete=True,observed_body_bytes=42,response_sha256='a'*64,raw='PRIVATE_TOKEN'))
        row=dict(schema='finam.md.lifecycle.v1',event='REST_RESYNC_REJECTED',instrument='imoexf',at_ms=1796293442501,connection_generation=4,details=dict(rest_resync=d))
        text=render(row,ZoneInfo('Europe/Moscow'))
        for field in ('REST_RESYNC_REJECTED','rest_stage=ADMISSION','rest_reason=SNAPSHOT:BODY','rest_http_status=200','rest_auth_generation=16','rest_retryable=false','rest_response_sha256='+'a'*64):self.assertIn(field,text)
        self.assertNotIn('PRIVATE',text)
        d['reason']={'FETCH':'PRIVATE'};d['stage']='PRIVATE';d['fetch_failure']='PRIVATE';d['metadata']['response_sha256']='PRIVATE'
        self.assertNotIn('PRIVATE',render(row,ZoneInfo('Europe/Moscow')))
    def test_continuous_instance_and_veto_closed_fields_only(self):
        v=dict(schema='finam.md.lifecycle.v1',event='PUBLICATION_VETO',instrument='imoexf',at_ms=1795680000000,connection_generation=2,
            instance_id='a'*64,details=dict(reason='CALENDAR_VETO',raw='PRIVATE'))
        text=render(v,ZoneInfo('Europe/Moscow'))
        self.assertIn('instance='+'a'*64,text);self.assertIn('CALENDAR_VETO',text);self.assertNotIn('PRIVATE',text)
        v['instance_id']='PRIVATE'
        self.assertNotIn('PRIVATE',render(v,ZoneInfo('Europe/Moscow')))
    def test_new_diagnostics_render_only_closed_vocabulary(self):
        row=dict(schema='finam.md.lifecycle.v1',event='PROTOCOL_REJECTED',instrument='riz6',at_ms=1795680000000,connection_generation=12,details=dict(
            auth_generation=90,protocol=dict(stage='IDENTITY',reason='FOREIGN_BINDING',frame_kind='TEXT',frame_bytes=123,binding_matches=False,retryable=False,raw='PRIVATE_DO_NOT_LOG')))
        text=render(row,ZoneInfo('Europe/Moscow'))
        self.assertIn('protocol_reason=FOREIGN_BINDING',text);self.assertIn('retryable=false',text);self.assertNotIn('PRIVATE',text)
        row['details']['protocol']['reason']='PRIVATE_DO_NOT_LOG'
        self.assertNotIn('PRIVATE',render(row,ZoneInfo('Europe/Moscow')))
    def test_transition_visible_but_unknown_private_fields_never_rendered(self):
        v=dict(schema='finam.md.lifecycle.v1',event='BARS_RECEIVED',instrument='imoexf',at_ms=1795680000000,connection_generation=2,account_id='DO_NOT_PRINT',details=dict(rows=1,token='DO_NOT_PRINT',reason='DO_NOT_PRINT'))
        text=render(v,ZoneInfo('Europe/Moscow'));self.assertIn('BARS_RECEIVED',text);self.assertIn('gen=2',text);self.assertIn('rows=1',text);self.assertNotIn('DO_NOT_PRINT',text)
    def test_foreign_schema_and_provider_strings_are_not_logs(self):
        for v in [dict(schema='provider',event='START',instrument='imoexf'),dict(schema='finam.md.lifecycle.v1',event='PRIVATE_PROVIDER_STRING',instrument='imoexf')]:self.assertIsNone(render(v,ZoneInfo('Europe/Moscow')))
    def test_restart_pid_and_source_hold_remain_distinguishable(self):
        v=dict(schema='finam.md.lifecycle.v1',event='SOURCE_HOLD',instrument='imoexf',at_ms=1795680000000,connection_generation=1,pid=101,sequence=7,details=dict(reason='CANONICAL_INTEGRITY'))
        first=render(v,ZoneInfo('Europe/Moscow'));v['pid']=102
        second=render(v,ZoneInfo('Europe/Moscow'))
        self.assertIn('pid=101',first);self.assertIn('pid=102',second);self.assertIn('sequence=7',second);self.assertIn('SOURCE_HOLD',second);self.assertIn('CANONICAL_INTEGRITY',second);self.assertNotEqual(first,second)
    def test_eod_accounting_is_not_a_fake_bar(self):
        v=dict(schema='finam.md.lifecycle.v1',event='EOD_ACCOUNTED',instrument='imoexf',at_ms=1795680000000,connection_generation=0,timeframe_seconds=600,details=dict(rows=3,empty_slots=1))
        line=render(v,ZoneInfo('Europe/Moscow'));self.assertIn('tf=600',line);self.assertIn('empty_slots=1',line);self.assertIn('EOD_ACCOUNTED',line)
    def test_r1_confirmation_and_plan_only_scope_are_visible(self):
        v=dict(schema='finam.md.lifecycle.v1',event='EOD_ACCOUNTED',instrument='imoexf',at_ms=1795680000000,connection_generation=0,timeframe_seconds=600,details=dict(confirmed_at_ms=1795680000000,full_day_attested=False))
        line=render(v,ZoneInfo('Europe/Moscow'));self.assertIn('confirmed_at_ms=',line);self.assertIn('full_day_attested=false',line)
        v['event']='TRANSPORT_OBSERVING';v['details']=dict(fresh_bar_observed=False)
        line=render(v,ZoneInfo('Europe/Moscow'));self.assertIn('TRANSPORT_OBSERVING',line);self.assertNotIn('READY',line)
if __name__=='__main__':unittest.main()
