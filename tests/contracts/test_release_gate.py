import importlib.util
import pathlib
import subprocess
import sys
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[2] / 'scripts/release_gate.py'
spec = importlib.util.spec_from_file_location('release_gate', SCRIPT)
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


class ReleaseGateTests(unittest.TestCase):
    def setUp(self):
        self.sha = 'a' * 40
        self.results = dict.fromkeys(gate.REQUIRED, 'success')

    def test_all_success_is_not_production_permission(self):
        result = gate.assess(self.sha, self.results)
        self.assertTrue(result['technical_gates_passed'])
        self.assertFalse(result['production_release_authorized'])

    def test_each_gate_failure_cancelled_skipped_or_unknown_blocks(self):
        for name in gate.REQUIRED:
            for status in ('failure', 'cancelled', 'skipped', '', 'unknown'):
                self.assertFalse(gate.assess(self.sha, {**self.results, name: status})['technical_gates_passed'])

    def test_missing_extra_or_invalid_sha_rejected(self):
        for results in ({}, {**self.results, 'extra': 'success'}):
            with self.assertRaises(ValueError):
                gate.assess(self.sha, results)
        with self.assertRaises(ValueError):
            gate.assess('main', self.results)

    def test_cli_exit_status(self):
        for status, expected in [('success', 0), ('failure', 1)]:
            args = [sys.executable, str(SCRIPT), '--commit', self.sha]
            for name in gate.REQUIRED:
                args += ['--' + name.replace('_', '-'), status if name == 'locks' else 'success']
            self.assertEqual(subprocess.run(args, capture_output=True).returncode, expected)

    def test_missing_or_unexpected_cli_status_retains_blocked_report(self):
        import json
        for status in ('', 'unexpected'):
            args = [sys.executable, str(SCRIPT), '--commit', self.sha]
            for name in gate.REQUIRED:
                args += ['--' + name.replace('_', '-'), status if name == 'locks' else 'success']
            completed = subprocess.run(args, capture_output=True, text=True)
            self.assertEqual(completed.returncode, 1)
            report = json.loads(completed.stdout)
            self.assertFalse(report['technical_gates_passed'])
            self.assertFalse(report['production_release_authorized'])
            self.assertEqual(report['gates']['locks'], status)

    def test_omitted_cli_status_retains_blocked_report(self):
        import json
        args = [sys.executable, str(SCRIPT), '--commit', self.sha]
        for name in gate.REQUIRED:
            if name != 'locks':
                args += ['--' + name.replace('_', '-'), 'success']
        completed = subprocess.run(args, capture_output=True, text=True)
        self.assertEqual(completed.returncode, 1)
        self.assertEqual(json.loads(completed.stdout)['gates']['locks'], '')
