import hashlib,json,os,pathlib,platform,stat,time,urllib.request,urllib.error,datetime as dt
def need(v,c):
 if not v:raise ValueError(c)
def trusted(path):
 p=pathlib.Path(path)
 for a in [p,*p.parents]:
  s=a.lstat();need(not stat.S_ISLNK(s.st_mode) and s.st_uid==0 and not s.st_mode&0o022,'PRIVATE_ANCESTOR')
 s=p.lstat();need(stat.S_ISREG(s.st_mode) and s.st_gid==0 and stat.S_IMODE(s.st_mode)==0o600 and s.st_nlink==1 and s.st_size<=16384,'PRIVATE_METADATA');return p.read_bytes()
def stamp(v):return int(dt.datetime.fromisoformat(v.replace('Z','+00:00')).timestamp()*1000)
def now():return time.time_ns()//1000000
def parse(raw):
 def pairs(items):
  out={}
  for k,v in items:need(k not in out,'DUPLICATE_JSON');out[k]=v
  return out
 return json.loads(raw,object_pairs_hook=pairs,parse_constant=lambda _:(_ for _ in ()).throw(ValueError('NONFINITE_JSON')))
class NoRedirect(urllib.request.HTTPRedirectHandler):
 def redirect_request(self,*a,**kw):return None
def run():
 binding=parse(trusted('/etc/moex-signal-shadow/approvals/candle-session-20261102-0700-account.private.json'))
 need(binding['read_only_credentials'] is True and binding['auth_policy']=='provider_expiry_readonly_rtsx_v1','BINDING_POLICY')
 account=binding['account_id'];secret=trusted('/etc/moex-signal-shadow/credentials/finam-read-only-secret').decode().strip()
 opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),NoRedirect());records=[];sensitive=[account,secret]
 def request(path,payload=None,token=None):
  started=now();headers={'Accept':'application/json','Accept-Encoding':'identity'}
  if token:headers['Authorization']='Bearer '+token
  if payload is not None:headers['Content-Type']='application/json'
  method='POST' if payload is not None else 'GET'
  need((method=='POST' and path in ['/v1/sessions','/v1/sessions/details']) or (method=='GET' and path in ['/v1/assets/'+x+'%40RTSX/schedule' for x in ['IMOEXF','USDRUBF','RIZ6']]),'HTTP_ROUTE')
  req=urllib.request.Request('https://api.finam.ru'+path,data=json.dumps(payload,separators=(',',':')).encode() if payload is not None else None,headers=headers,method=method)
  with opener.open(req,timeout=4.5) as r:
   raw=r.read(65537);end=now();length=r.headers.get('Content-Length');status=r.status
  need(status==200 and len(raw)<=65536 and (length is None or int(length)==len(raw)) and 0<=end-started<=5000,'HTTP_COMPLETE_CLOCK')
  records.append(dict(method=method,status=status,requested_at_ms=started,received_at_ms=end,bytes=len(raw)))
  value=parse(raw)
  if method=='GET':
   need(not any(s and s.encode() in raw for s in sensitive),'PUBLIC_REDACTION')
   return dict(method=method,endpoint='https://api.finam.ru'+path.replace('%40','@'),requested_at_ms=started,received_at_ms=end,status=status,transport_complete=True,declared_body_bytes=int(length) if length is not None else None,response_sha256=hashlib.sha256(raw).hexdigest(),raw_body=raw.decode())
  return value
 token=request('/v1/sessions',{'secret':secret})['token'];sensitive.append(token)
 details=request('/v1/sessions/details',{'token':token});sensitive+=details.get('account_ids',[])
 need(details.get('readonly') is True and account in details['account_ids'],'AUTH_READONLY_ACCOUNT')
 need(any(p.get('mic')=='RTSX' and type(p.get('delay_minutes')) is int and p.get('delay_minutes')==0 and p.get('quote_level')=='QUOTE_LEVEL_DEPTH_OF_MARKET' for p in details.get('md_permissions',[])),'AUTH_PERMISSION')
 need(150000<stamp(details['expires_at'])-now()<=86400000,'AUTH_EXPIRY')
 calendars={}
 for name,symbol in [('imoexf','IMOEXF'),('usdrubf','USDRUBF'),('riz6','RIZ6')]:
  need(stamp(details['expires_at'])-now()>120000,'AUTH_CURRENT')
  try:
   calendars[name]=request('/v1/assets/'+symbol+'%40RTSX/schedule',token=token)
   need(parse(calendars[name]['raw_body'])['symbol']==symbol+'@RTSX','CALENDAR_SYMBOL')
  except Exception:
   # Per-lane calendar failure is not an auth waiver and never fabricates a Plan.
   # Runtime production admission owns M10 HOLD; independent M1 remains allowed.
   calendars[name]=dict(collection_status='UNAVAILABLE_M10_NOT_ADMITTED',symbol=symbol+'@RTSX',recorded_at_ms=now())
 out=dict(status='READ_ONLY_CALENDARS_COLLECTED_NOT_EXECUTION_ADMISSION',captured_at_ms=now(),sources=calendars,
  auth=dict(readonly=True,selected_account_sha256=hashlib.sha256(account.encode()).hexdigest(),selected_account_membership_verified=True,actual_expires_at=details['expires_at'],rtsx_zero_delay_verified=True,token_retained=False),
  requests=records,architecture=platform.machine(),libc=platform.libc_ver(),binding_sha256=hashlib.sha256(trusted('/etc/moex-signal-shadow/approvals/candle-session-20261102-0700-account.private.json')).hexdigest(),
  ws=False,shadow=False,orders=False,remote_file_writes=False)
 body=json.dumps(out,sort_keys=True,separators=(',',':')).encode();need(not any(s and s.encode() in body for s in sensitive),'PUBLIC_RESULT');return body
try:print(run().decode())
except Exception:print('{"status":"HOLD_CALENDAR_COLLECTION_DETAILS_WITHHELD"}');raise SystemExit(1)
