#!/usr/bin/env python3
"""Local diagnostics only: never an attestation or production authorization."""
import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
CHECKS = [
    ('contracts', '.', ['python3', '-m', 'unittest', 'discover', '-s', 'tests/contracts', '-v']),
    ('structure', '.', ['python3', 'scripts/verify.py']),
    ('frontend-parsers', '.', ['node', '--test', 'web/tests/research-catalog.test.mjs', 'web/tests/research-review.test.mjs']),
]
for name, directory in [('research', 'research/evolution-fabric'), ('connector', 'connectors/publicfeeds'), ('environment', 'services/environment-models')]:
    CHECKS.extend([(name+'-race', directory, ['go', 'test', '-race', '-count=1', './...']),
                   (name+'-vet', directory, ['go', 'vet', './...'])])
for name, script in [('evolution', 'run_evolution'), ('scientific', 'run_qualification'), ('trusted', 'run_trusted'), ('catalogue', 'run_review'), ('environment', 'run_model_worker')]:
    CHECKS.append((name+'-e2e', '.', ['bash', 'tests/e2e/'+script+'.sh']))
REMOTE = ['Rust build/test/fmt/clippy', 'PostGIS and migrations', 'React build and browser E2E', 'Docker isolation and image', 'dependency vulnerability audit', 'GitHub aggregate gate']


def run_check(check, output, timeout):
    name, cwd, command = check
    log = output / (name + '.log')
    result = {'id': name, 'command': command, 'cwd': cwd, 'log': log.name}
    started = time.monotonic()
    required = [command[0]] + (['go'] if name.endswith('-e2e') else [])
    missing = [tool for tool in required if shutil.which(tool) is None]
    if missing:
        log.write_text('Missing executable(s): ' + ', '.join(missing) + '\n')
        result.update(status='blocked', missing=missing)
    else:
        with log.open('wb') as stream:
            try:
                env = {key: value for key, value in os.environ.items() if not key.startswith('SWP_')}
                env['SWP_CATALOG_E2E'] = '1'
                with subprocess.Popen(command, cwd=ROOT / cwd, env=env, stdout=stream, stderr=subprocess.STDOUT, start_new_session=True) as p:
                    try:
                        code = p.wait(timeout=timeout)
                        result.update(status='pass' if code == 0 else 'fail', exit_code=code)
                    except subprocess.TimeoutExpired:
                        try:
                            os.killpg(p.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                        p.wait()
                        result.update(status='timeout', reason='per-command timeout')
            except OSError as exc:
                result.update(status='blocked', reason=str(exc))
    result['seconds'] = round(time.monotonic() - started, 3)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path, help='new evidence directory')
    parser.add_argument('--timeout', type=int, default=180, help='seconds per command')
    args = parser.parse_args()
    if not 1 <= args.timeout <= 1800:
        parser.error('timeout out of range')
    args.out.mkdir(parents=True, exist_ok=False)
    results = []
    for check in CHECKS:
        result = run_check(check, args.out, args.timeout)
        results.append(result)
        print(result['id'], result['status'], flush=True)
    report = {'schema': 'SWP-local-qualification-v1', 'checks': results,
              'lockfiles_present': {name: (ROOT / name).is_file() and (ROOT / name).stat().st_size > 0 for name in ('Cargo.lock', 'web/package-lock.json')},
              'not_executed_by_runner': REMOTE,
              'local_checks_passed': all(r['status'] == 'pass' for r in results),
              'technical_gates_passed': False, 'production_release_authorized': False}
    (args.out / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    return 0 if report['local_checks_passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
