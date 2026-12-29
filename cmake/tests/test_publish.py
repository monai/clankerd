import os
from pathlib import Path
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / 'scripts' / 'publish.sh'


class BundlePublication(unittest.TestCase):
    def setUp(self):
        work = Path(self.enterContext(TemporaryDirectory())).resolve()
        self.stage = work / 'stage'
        self.stage.mkdir()
        self.payload = self.stage / 'payload'
        self.payload.write_text('first')
        self.payload.chmod(0o644)
        self.alias = self.stage / 'alias'
        self.alias.symlink_to('payload')
        self.output = work / 'artifact'
        self.bundles = work / 'artifact.bundles'

    def publish(self, ok=True):
        result = subprocess.run(
            ['sh', str(SCRIPT), str(self.stage), str(self.output), sys.executable],
            text=True, capture_output=True, timeout=30,
        )
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        return result

    def test_reuses_bundle_when_only_timestamps_change(self):
        self.publish()
        original = self.output.readlink()
        os.utime(self.payload, (1, 1))
        self.publish()
        self.assertEqual(self.output.readlink(), original)
        self.assertEqual(len(list(self.bundles.iterdir())), 1)

    def test_publishes_changes_and_preserves_previous_bundle(self):
        self.publish()
        original = self.output.resolve(strict=True)
        for change in (
            lambda: self.payload.chmod(0o755),
            self.alias.unlink,
            lambda: self.alias.symlink_to('other'),
            lambda: self.payload.write_text('second'),
        ):
            previous = self.output.readlink()
            change()
            self.publish()
            self.assertNotEqual(self.output.readlink(), previous)
        self.assertEqual((self.output / 'payload').read_text(), 'second')
        self.assertEqual(stat.S_IMODE((self.output / 'payload').stat().st_mode), 0o755)
        self.assertEqual((self.output / 'alias').readlink(), Path('other'))
        self.assertEqual((original / 'payload').read_text(), 'first')
        self.assertEqual((original / 'alias').readlink(), Path('payload'))

    def test_rejects_directory_and_unrelated_symlink(self):
        self.output.mkdir()
        self.assertIn('Publication path must be absent', self.publish(ok=False).stderr)
        self.output.rmdir()
        self.output.symlink_to(self.stage, target_is_directory=True)
        self.assertIn('points outside', self.publish(ok=False).stderr)
        self.assertEqual(self.output.readlink(), self.stage)
        self.assertFalse(self.bundles.exists())

    def test_failed_publication_preserves_existing_bundle(self):
        self.publish()
        original = self.output.resolve(strict=True)
        self.stage.rename(self.stage.with_name('removed'))
        self.publish(ok=False)
        self.assertEqual(self.output.resolve(strict=True), original)
        self.assertEqual((self.output / 'payload').read_text(), 'first')
        self.assertEqual(list(self.bundles.iterdir()), [original])
