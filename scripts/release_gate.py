#!/usr/bin/env python3
"""Fail-closed aggregation of same-run GitHub job conclusions (not attestation)."""
import argparse
import json
import re
import sys

REQUIRED = ('core', 'research', 'dependencies', 'locks', 'browser', 'api_image')


def assess(commit, results):
    if not re.fullmatch(r'[0-9a-f]{40}', commit):
        raise ValueError('full Git commit SHA required')
    if set(results) != set(REQUIRED):
        raise ValueError('exact required gate set must be supplied')
    return {'commit': commit, 'gates': {name: results[name] for name in REQUIRED},
            'technical_gates_passed': all(results[name] == 'success' for name in REQUIRED),
            'production_release_authorized': False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--commit', required=True)
    for gate in REQUIRED:
        parser.add_argument('--' + gate.replace('_', '-'), default='')
    args = vars(parser.parse_args())
    commit = args.pop('commit')
    try:
        report = assess(commit, args)
    except ValueError as exc:
        parser.error(str(exc))
    print(json.dumps(report, indent=2))
    return 0 if report['technical_gates_passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
