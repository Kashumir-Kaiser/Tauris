import subprocess
import sys
import unittest


def run_cli(*args):
    return subprocess.run(
        [sys.executable, "-m", "tauris", *args], capture_output=True, text=True
    )


class CliTests(unittest.TestCase):
    def test_default_greeting(self):
        result = run_cli()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "Hello, Tauris!\n")

    def test_custom_name(self):
        result = run_cli("Ada Lovelace")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "Hello, Ada Lovelace!\n")

    def test_unknown_option(self):
        result = run_cli("--unknown")
        self.assertEqual(result.returncode, 2)
        self.assertIn("--unknown", result.stderr)
