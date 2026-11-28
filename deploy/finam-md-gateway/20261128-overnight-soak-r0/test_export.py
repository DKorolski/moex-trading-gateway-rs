import copy,json,multiprocessing as mp,socket,subprocess,tempfile,time,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import common as c,redis_io as rio,containment

class FakeRedis:
    def __init__(self,count=1500,payload_size=1):
        self.calls=[];self.fail=None;self.rows={}
        for lane in ['imoexf','usdrubf','riz6']:
            base='finam_md_v1:'+c.RUN+':'+lane
            for suffix,n in [('m1',count),('m10',200),('sessions',4)]:
                self.rows[base+':'+suffix]=[[str(1000000+i)+'-0',dict(values_sha256='a'*64,payload=json.dumps(dict(fixture='x'*payload_size,index=i)))] for i in range(n)]
    def raw(self,rows):return [[rid.encode(),[b'values_sha256',f['values_sha256'].encode(),b'payload',f['payload'].encode()]] for rid,f in rows]
    def command(self,*args):
        self.calls.append(args);cmd,key=args[:2]
        if cmd=='GET':return None if self.fail!='frontier' else (b'first' if len(self.calls)<5 else b'changed')
        if cmd=='INFO':return b'fixture:1\r\n'
        rows=self.rows[key]
        if cmd=='XLEN':return len(rows)
        if cmd=='XREVRANGE':return self.raw(rows[-1:])
        assert cmd=='XRANGE'
        cursor,end=args[2:4];n=args[5]
        selected=[r for r in rows if (cursor=='-' or rio.stream_id(r[0])>rio.stream_id(cursor[1:])) and rio.stream_id(r[0])<=rio.stream_id(end)]
        if self.fail=='duplicate' and cursor!='-':selected=[rows[0]]+selected
        if self.fail=='empty':selected=[]
        return self.raw(selected[:n])

class Pages(unittest.TestCase):
    def test_more_than_1441_rows_three_lanes_exactly_once(self):
        fake=FakeRedis();out=rio.snapshot_from(fake,c.contract())
        self.assertTrue(out['pagination_complete']);self.assertFalse(out['truncated'])
        for lane in ['imoexf','usdrubf','riz6']:
            self.assertEqual(len(out['streams']['finam_md_v1:'+c.RUN+':'+lane+':m1']),1500)
        self.assertTrue(all(a[-1]==16 for a in fake.calls if a[0]=='XRANGE'))
        self.assertTrue(any(a[2].startswith('(') for a in fake.calls if a[0]=='XRANGE' and a[2]!='-'))
    def test_larger_than_old_16mib_complete_not_unbounded(self):
        fake=FakeRedis(count=1600,payload_size=3500);out=rio.snapshot_from(fake,c.contract())
        self.assertGreater(len(c.enc(out)),16*1024*1024);self.assertLess(len(c.enc(out)),c.contract()['snapshot_max_bytes'])
    def test_row_cap_size_cap_and_missing_page_fail_closed(self):
        for edit in ['rows','bytes','empty','duplicate','frontier']:
            fake=FakeRedis(count=1500);config=copy.deepcopy(c.contract())
            if edit=='rows':config['snapshot_row_caps']['m1']=1499
            elif edit=='bytes':config['snapshot_max_bytes']=100
            else:fake.fail=edit
            with self.subTest(edit=edit),self.assertRaises(c.Hold):rio.snapshot_from(fake,config)
    def test_unsafe_row_shape_and_ids_rejected(self):
        for rows in [[[b'1-0',[b'payload',b'{}']]],[[b'1-0',[b'payload',b'{}',b'payload',b'{}']]],[[b'bad',[b'payload',b'{}',b'values_sha256',b'a'*64]]]]:
            with self.subTest(rows=rows),self.assertRaises(c.Hold):rio.page_rows(rows)

class StopIndependence(unittest.TestCase):
    def run_case(self,slow_md=False,slow_export=False):
        ctx=mp.get_context('fork');seen=ctx.Queue();now=time.monotonic();dispatch=now+1.6;end=now+3
        t=dict(redis_stop_ms=int(dispatch*1000),wall_mono_offset_ms=0)
        def role(api,name,emergency,until,directory):
            seen.put((name,time.monotonic()));return dict(role=name,contained=True,forced=False,logging_complete=True,witness={})
        def md(*a,**kw):
            if slow_md:time.sleep(2)
            return {'md':dict(contained=not slow_md,forced=False,logging_complete=True,witness={})}
        def export(*a):
            if slow_export:time.sleep(5)
        with tempfile.TemporaryDirectory() as d,patch.object(containment,'one_role',side_effect=role),patch.object(containment,'lanes',side_effect=md),\
            patch.object(containment,'_snapshot',side_effect=export),patch.object(containment,'record',return_value=True),\
            patch.object(containment,'seal_export_completion',return_value=True):
            result=containment.normal_stop(SimpleNamespace(DATA=Path(d)),t,end,Path(d))
        name,at=seen.get(timeout=1);seen.close();seen.join_thread()
        self.assertEqual(name,'redis');self.assertLess(abs(at-dispatch),.3);self.assertTrue(result['redis']['contained'])
        self.assertLess(time.monotonic(),end+.3)
        return result
    def test_hung_export_cannot_postpone_redis_dispatch(self):
        result=self.run_case(slow_export=True);self.assertFalse(result['md']['snapshot_saved'])
    def test_slow_md_cannot_postpone_redis_dispatch(self):self.run_case(slow_md=True)
    def test_export_success_does_not_move_redis_dispatch(self):self.assertTrue(self.run_case()['md']['snapshot_saved'])

class NativeLocalRedis(unittest.TestCase):
    def test_unix_socket_pagination_and_reader_acl(self):
        import shutil
        binary=shutil.which('redis-server')
        if not binary:self.skipTest('local Redis unavailable; native qualification remains separate')
        with tempfile.TemporaryDirectory(prefix='finam-md-fixture-',dir='/tmp') as d:
            root=Path(d);sock=root/'r.sock'
            with (root/'redis.log').open('wb') as log:
                process=subprocess.Popen([binary,'--port','0','--unixsocket',str(sock),'--save','','--appendonly','no',
                    '--dir',str(root),'--requirepass','fixture-not-a-secret','--maxmemory','128mb','--maxmemory-policy','noeviction'],stdout=log,stderr=log)
                try:
                    deadline=time.monotonic()+5
                    while not sock.exists():
                        self.assertIsNone(process.poll());self.assertLess(time.monotonic(),deadline);time.sleep(.02)
                    def connect(*a,**kw):
                        client=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM);client.settimeout(2);client.connect(str(sock));return client
                    writer=rio.Redis.__new__(rio.Redis);writer.end=time.monotonic()+60;writer.s=connect();writer.f=writer.s.makefile('rb')
                    writer.command('AUTH','fixture-not-a-secret');writer.command('SELECT',15)
                    prefix='finam_md_v1:'+c.RUN+':*'
                    writer.command('ACL','SETUSER','md_reader','on','>fixture-reader','~'+prefix,'-@all',
                        '+auth','+select','+xrange','+xrevrange','+xlen','+get','+info')
                    for lane in ['imoexf','usdrubf','riz6']:
                        key='finam_md_v1:'+c.RUN+':'+lane+':m1'
                        for n in range(1500):writer.command('XADD',key,str(1000000+n)+'-0','values_sha256','a'*64,'payload','{"fixture":true}')
                        large=json.dumps(dict(fixture_transport_only='x'*30000))
                        for n in range(200):writer.command('XADD','finam_md_v1:'+c.RUN+':'+lane+':m10',str(1000000+n)+'-0','values_sha256','a'*64,'payload',large)
                    with patch.object(rio.socket,'create_connection',side_effect=connect):reader=rio.Redis('fixture-reader')
                    try:
                        begin=time.monotonic();out=rio.snapshot_from(reader,c.contract());elapsed=time.monotonic()-begin
                        self.assertEqual(len(out['streams'][key]),1500)
                        self.assertGreater(out['body_bytes'],16*1024*1024);self.assertLess(elapsed,12)
                        print(json.dumps(dict(status='LOCAL_REDIS_TRANSPORT_FIXTURE_METRICS_NOT_MARKET_DATA',bytes=out['body_bytes'],elapsed_seconds=elapsed,
                            m1_rows=4500,m10_rows=600,network='AF_UNIX_ONLY',linux_systemd_qualified=False)))
                        with self.assertRaises(c.Hold):reader.command('SET',key,'forbidden')
                    finally:reader.close();writer.close()
                finally:
                    process.terminate()
                    try:process.wait(timeout=5)
                    except subprocess.TimeoutExpired:process.kill();process.wait(timeout=5)

if __name__=='__main__':unittest.main()
