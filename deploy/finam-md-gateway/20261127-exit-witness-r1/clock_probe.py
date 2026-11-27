import datetime,json,socket,struct,subprocess,time
def command(*args):return subprocess.check_output(args,text=True,timeout=20)
sync=command('timedatectl','show-timesync','--all')
server=next(l.split('=',1)[1] for l in sync.splitlines() if l.startswith('ServerAddress='))
def stamp(v):
 v+=2208988800
 return struct.pack('!II',int(v),int((v-int(v))*2**32))
def seconds(b):
 a,c=struct.unpack('!II',b);return a-2208988800+c/2**32
samples=[]
for i in range(3):
 with socket.socket(socket.AF_INET,socket.SOCK_DGRAM) as sock:
  sock.settimeout(3);sock.connect((server,123))
  t1=time.time();m1=time.monotonic();packet=bytes([0x23])+bytes(39)+stamp(t1)
  sock.send(packet);reply=sock.recv(1024);t4=time.time();m4=time.monotonic()
 assert len(reply)>=48 and reply[24:32]==packet[40:48]
 assert reply[0]>>6!=3 and reply[0]&7==4 and 1<=reply[1]<=15
 t2=seconds(reply[32:40]);t3=seconds(reply[40:48]);assert t3>=t2
 delay=(t4-t1)-(t3-t2);offset=((t2-t1)+(t3-t4))/2
 assert delay>=-0.001 and abs((t4-t1)-(m4-m1))<0.001
 rootdelay=struct.unpack('!i',reply[4:8])[0]/65536
 dispersion=struct.unpack('!I',reply[8:12])[0]/65536
 precision=2**struct.unpack('!b',reply[3:4])[0]
 # Conservative NTP-derived estimate: absolute offset + path uncertainty +
 # advertised upstream uncertainty + 1ms local clock/sampling allowance.
 bound=abs(offset)+max(delay,0)/2+max(rootdelay,0)/2+dispersion+precision+0.001
 samples.append(dict(sent_at=datetime.datetime.fromtimestamp(t1,datetime.timezone.utc).isoformat(),
  received_at=datetime.datetime.fromtimestamp(t4,datetime.timezone.utc).isoformat(),
  request_hex=packet.hex(),response_hex=reply.hex(),roundtrip_seconds=delay,
  offset_seconds=offset,root_delay_seconds=rootdelay,root_dispersion_seconds=dispersion,
  uncertainty_estimate_ms=bound*1000))
 time.sleep(.2)
bound=max(s['uncertainty_estimate_ms'] for s in samples)
print(json.dumps(dict(status='PASS' if bound<=100 else 'HOLD_CLOCK',
captured_at=datetime.datetime.now(datetime.timezone.utc).isoformat(),timesync_raw=sync,
clock_server=server,ntp_samples=samples,clock_uncertainty_estimate_ms=bound,
clock_method='NTP offset + RTT/2 + root delay/2 + root dispersion + server precision + 1ms; unauthenticated',
installation_checked=False,activated=False)))
