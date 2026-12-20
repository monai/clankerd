from contextlib import ExitStack
import hashlib
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / 'Download.cmake'


class VerifiedDownloads(unittest.TestCase):
    def setUp(self):
        work = Path(self.enterContext(TemporaryDirectory()))
        self.source = work / 'source'
        self.payload = b'verified input' * 65536
        self.source.write_bytes(self.payload)
        self.digest = hashlib.sha256(self.payload).hexdigest()
        self.output = work / 'cache' / 'archive'

    def command(self, digest=None):
        return [
            'cmake', f'-DURL={self.source.as_uri()}', f'-DOUTPUT={self.output}',
            f'-DSHA256={digest or self.digest}', '-P', str(SCRIPT),
        ]

    def download(self, digest=None):
        return subprocess.run(self.command(digest), capture_output=True, text=True, timeout=30)

    def test_bad_download_cleans_up(self):
        result = self.download('0' * 64)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Downloaded input failed SHA256 verification', result.stderr)
        self.assertEqual(list(self.output.parent.iterdir()), [])

    def test_verified_cache_is_reused_and_corruption_is_rejected(self):
        result = self.download()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.source.unlink()
        result = self.download()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.output.read_bytes(), self.payload)
        self.output.write_bytes(b'corrupt')
        result = self.download()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Cached input failed SHA256 verification', result.stderr)
        self.assertEqual(self.output.read_bytes(), b'corrupt')

    def test_concurrent_downloads_leave_only_the_verified_archive(self):
        results = []
        with ExitStack() as processes:
            running = [
                processes.enter_context(subprocess.Popen(
                    self.command(digest), stderr=subprocess.PIPE, text=True
                ))
                for digest in (self.digest, self.digest, '0' * 64)
            ]
            for process in running:
                try:
                    _, stderr = process.communicate(timeout=30)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.communicate()
                    raise
                results.append((process.returncode, stderr))
        for status, stderr in results[:2]:
            self.assertEqual(status, 0, stderr)
        self.assertNotEqual(results[2][0], 0)
        self.assertEqual(self.output.read_bytes(), self.payload)
        self.assertEqual(list(self.output.parent.iterdir()), [self.output])
