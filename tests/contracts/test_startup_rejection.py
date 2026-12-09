"""Exercise the negative startup oracle against real subprocesses, not Rust mocks."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / 'tests/e2e/expect_startup_rejection.py'
DIAGNOSTIC = 'valid optional research catalogue configuration: "catalogue size or digest mismatch"'


class StartupRejectionTests(unittest.TestCase):
    def run_case(self, code, timeout='2', executable=sys.executable):
        with tempfile.TemporaryDirectory() as temp:
            log = Path(temp) / 'startup.log'
            result = subprocess.run([sys.executable, str(HELPER), '--timeout', timeout,
                                     '--expected', DIAGNOSTIC, '--log', str(log), '--',
                                     executable, '-c', code], capture_output=True, text=True, timeout=5)
            self.assertTrue(log.is_file(), result.stderr)
            return result.returncode, log.read_text()

    def test_expected_panic_passes(self):
        status, log = self.run_case(f'import sys; print({DIAGNOSTIC!r}, file=sys.stderr); sys.exit(101)')
        self.assertEqual(status, 0)
        self.assertIn(DIAGNOSTIC, log)

    def test_unrelated_failure_rejected(self):
        self.assertNotEqual(self.run_case('raise SystemExit(1)')[0], 0)
        self.assertNotEqual(self.run_case('raise SystemExit(101)')[0], 0)

    def test_success_and_wrong_exit_rejected_even_with_diagnostic(self):
        for status in (0, 1, 126, 127):
            with self.subTest(status=status):
                self.assertNotEqual(self.run_case(f'import sys; print({DIAGNOSTIC!r}, file=sys.stderr); sys.exit({status})')[0], 0)

    def test_timeout_and_missing_executable_rejected(self):
        self.assertNotEqual(self.run_case('import time; time.sleep(3)', timeout='0.1')[0], 0)
        self.assertNotEqual(self.run_case('', executable='/nonexistent/swp-fixture')[0], 0)

    def test_signal_rejected(self):
        self.assertNotEqual(self.run_case(f'import os, signal, sys; print({DIAGNOSTIC!r}, file=sys.stderr); os.kill(os.getpid(), signal.SIGTERM)')[0], 0)

    def test_stdout_alone_is_not_a_panic_diagnostic(self):
        self.assertNotEqual(self.run_case(f'print({DIAGNOSTIC!r}); raise SystemExit(101)')[0], 0)
