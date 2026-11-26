import unittest
from zoneinfo import ZoneInfo
from finam_md_log_view import render
class LogView(unittest.TestCase):
    def test_transition_visible_but_unknown_private_fields_never_rendered(self):
        v=dict(schema='finam.md.lifecycle.v1',event='BARS_RECEIVED',instrument='imoexf',at_ms=1795680000000,connection_generation=2,account_id='DO_NOT_PRINT',details=dict(rows=1,token='DO_NOT_PRINT',reason='DO_NOT_PRINT'))
        text=render(v,ZoneInfo('Europe/Moscow'));self.assertIn('BARS_RECEIVED',text);self.assertIn('gen=2',text);self.assertIn('rows=1',text);self.assertNotIn('DO_NOT_PRINT',text)
    def test_foreign_schema_and_provider_strings_are_not_logs(self):
        for v in [dict(schema='provider',event='START',instrument='imoexf'),dict(schema='finam.md.lifecycle.v1',event='PRIVATE_PROVIDER_STRING',instrument='imoexf')]:self.assertIsNone(render(v,ZoneInfo('Europe/Moscow')))
if __name__=='__main__':unittest.main()
