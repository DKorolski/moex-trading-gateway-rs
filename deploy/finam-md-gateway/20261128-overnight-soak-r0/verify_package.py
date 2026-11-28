"""Portable integrity checks, never installation/execution authorization."""
import hashlib, json, stat, zipfile
from pathlib import Path, PurePosixPath
def sha(b):return hashlib.sha256(b).hexdigest()
def safe(n):
    p=PurePosixPath(n)
    assert n and not p.is_absolute() and '\\' not in n and ':' not in n
    assert all(s not in ('','.','..','.git','__pycache__') for s in n.split('/'))
    assert not any(s.lower() in ('.env','credentials.json','secrets.json') or s.lower().endswith(('.pem','.ed25519','.p12','.pfx')) for s in p.parts)
def validate(entries):
    m=json.loads(entries['MANIFEST.json']);assert m['schema']=='finam.md.execution-package.v1'
    assert set(entries)==set(m['files'])|{'MANIFEST.json'}
    for n,v in m['files'].items():safe(n);assert sha(entries[n])==v['sha256'] and len(entries[n])==v['bytes']
    c=json.loads(entries['contract.json']);elf=entries['bin/finam-md-gateway']
    assert c['schema']=='finam.md.overnight-contract.v1' and c['run_id']==m['run_id']
    assert c['profile']=='md_overnight_v1' and type(c['duration_seconds']) is int and 7200<=c['duration_seconds']<=86400
    assert c['source_commit']==m['source_commit'] and sha(elf)==c['elf_sha256']==m['elf_sha256']
    assert elf[:6]==b'\x7fELF\x02\x01' and int.from_bytes(elf[18:20],'little')==62
    assert set(n for n in entries if n.startswith('bin/'))=={'bin/finam-md-gateway'}
    assert m['installed'] is False and m['activated'] is False
    assert all(c[k] is False for k in ['orders','models','db0','retry','rollover','adopt_previous'])
    a=json.loads(entries['authorization.example.json'])
    assert a['execution_review_accepted'] is a['operator_installation_authorized'] is a['operator_execution_authorized'] is False
    return dict(status='PASS_INTEGRITY_ONLY',manifest_sha256=sha(entries['MANIFEST.json']),members=len(entries))
def verify_directory(root):
    root=Path(root);entries={}
    for p in root.rglob('*'):
        assert not p.is_symlink()
        if p.is_dir():continue
        assert p.is_file();n=p.relative_to(root).as_posix();safe(n);entries[n]=p.read_bytes()
    result=validate(entries);m=json.loads(entries['MANIFEST.json'])
    for n,v in m['files'].items():assert (root/n).stat().st_mode&0o777==int(v['mode'],8)
    return result
def verify_zip(path):
    with zipfile.ZipFile(path) as z:
        assert z.testzip() is None and len(z.namelist())==len(set(z.namelist()))
        for v in z.infolist():safe(v.filename);assert stat.S_ISREG(v.external_attr>>16)
        entries={n:z.read(n) for n in z.namelist()};result=validate(entries);m=json.loads(entries['MANIFEST.json'])
        for n,v in m['files'].items():assert (z.getinfo(n).external_attr>>16)&0o777==int(v['mode'],8)
    return dict(result,sha256=sha(Path(path).read_bytes()))
if __name__=='__main__':
    import sys
    print(json.dumps(verify_zip(sys.argv[1]),sort_keys=True))
