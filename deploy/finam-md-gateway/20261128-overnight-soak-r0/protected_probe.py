import hashlib,json,pathlib,subprocess
p=pathlib.Path
run=json.loads((p(__file__).resolve().parent/'contract.json').read_bytes())['run_id']
rows=subprocess.check_output(['systemctl','list-unit-files','--no-pager','--no-legend'],text=True)
names=sorted({r.split()[0] for r in rows.splitlines() if any(s in r.split()[0] for s in ['finam','moex','shadow']) and '@.' not in r.split()[0] and not r.split()[0].startswith('finam-'+run+'-')})
units={n:subprocess.check_output(['systemctl','show',n,'-p','MainPID','-p','ActiveState','-p','ExecMainStartTimestampMonotonic'],text=True) for n in names}
files={str(f):hashlib.sha256(f.read_bytes()).hexdigest() for f in p('/etc/systemd/system').iterdir() if not f.name.startswith('finam-'+run+'-') and f.is_file() and not f.is_symlink() and any(s in f.name for s in ['finam','moex','shadow'])}
ids=[row.split()[0] for row in subprocess.check_output(['docker','ps','-a','--no-trunc','--format','{{.ID}} {{.Names}}'],text=True).splitlines() if 'finam-md-native-' not in row]
fmt='{{.Id}} {{.Name}} {{.Image}} {{.State.Status}} {{.State.ExitCode}} {{.State.Running}} {{.State.StartedAt}} {{.State.FinishedAt}}'
containers=[subprocess.check_output(['docker','inspect','--format',fmt,i],text=True).strip() for i in sorted(ids)]
print(json.dumps(dict(units=units,files=files,containers=containers),sort_keys=True))
