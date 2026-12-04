"""Portable strict-surface gate for the reference-only foundation, not deployment."""
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATE = ROOT / 'crates/finam-shadow-consumer'


def verify():
    pins = json.loads((CRATE / 'validation_pins.json').read_text())
    for name, expected in pins['sha256'].items():
        path = ROOT / name
        if path.is_symlink() or hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            raise ValueError('changed protected surface: ' + name)
    cargo = (CRATE / 'Cargo.toml').read_text()
    if 'reqwest.workspace' in cargo:
        raise ValueError('consumer must not acquire broker HTTP transport')
    for path in (CRATE / 'src').rglob('*.rs'):
        source = path.read_text()
        if 'tests' not in path.parts and any(route in source for route in ('Publisher::', 'Runtime::', 'reqwest::', 'tokio::net')):
            raise ValueError('consumer must not create a canonical writer/broker: ' + str(path))
    return dict(status='PASS_CONSUMER_STRICT_SURFACES', source_baseline=pins['source_commit'],
                protected_files=len(pins['sha256']), production_md_changed=False,
                numerical_kernels_changed=False, live_admission=False,
                operational_reader=True, native_qualification=False, deployment=False)


if __name__ == '__main__':
    print(json.dumps(verify(), indent=2))
