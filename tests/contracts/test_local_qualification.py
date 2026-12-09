import importlib.util
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[2] / 'scripts/qualify_local.py'
spec = importlib.util.spec_from_file_location('qualify_local', SCRIPT)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class LocalQualificationTests(unittest.TestCase):
    def test_missing_tool_is_blocked(self):
        with tempfile.TemporaryDirectory() as d, patch.object(runner.shutil, 'which', return_value=None):
            result = runner.run_check(('missing', '.', ['never-run']), Path(d), 1)
            self.assertEqual(result['status'], 'blocked')
            self.assertIn('never-run', (Path(d) / 'missing.log').read_text())

    def test_real_exit_status_and_logs(self):
        with tempfile.TemporaryDirectory() as d:
            for code, expected in ((0, 'pass'), (7, 'fail')):
                result = runner.run_check(('exit', '.', [sys.executable, '-c', f'print("evidence"); raise SystemExit({code})']), Path(d), 2)
                self.assertEqual(result['status'], expected)
                self.assertEqual(result['exit_code'], code)
                self.assertIn('evidence', (Path(d) / 'exit.log').read_text())

    def test_timeout_not_pass(self):
        with tempfile.TemporaryDirectory() as d:
            result = runner.run_check(('slow', '.', [sys.executable, '-c', 'import time; time.sleep(5)']), Path(d), 1)
            self.assertEqual(result['status'], 'timeout')
