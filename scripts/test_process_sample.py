"""Exercise the benchmark sampler against a real parent, child and grandchild."""
import os
import subprocess
import sys
import unittest

from process_sample import descendants


class ProcessSample(unittest.TestCase):
    def test_nested_and_empty(self):
        source = """
import subprocess,sys
with subprocess.Popen([sys.executable, '-c', 'import sys; sys.stdin.read()'],
                      stdin=subprocess.PIPE) as child:
    print(child.pid, flush=True)
    sys.stdin.readline()
    child.stdin.close()
"""
        with subprocess.Popen([sys.executable, "-c", source], text=True,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as parent:
            try:
                child = int(parent.stdout.readline())
                self.assertEqual(descendants(parent.pid), {child})
                self.assertEqual(descendants(child), set())
                self.assertIn(child, descendants(os.getpid()))
            finally:
                parent.stdin.close()
                parent.wait(timeout=10)

    def test_missing(self):
        with self.assertRaises(RuntimeError):
            descendants(-1)


if __name__ == "__main__":
    unittest.main()
