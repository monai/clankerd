"""Dev and stable presets build bundled libraries, never Homebrew ones.

Seam: CMakePresets.json and cmake/Inputs.cmake as a user configures them.
Expected pins come from `brew info` / `brew cat` in the VM (libkrun 1.19.8,
libkrunfw 5.6.4), not from the code under test.
"""
import json
import re
from pathlib import Path
import unittest

ROOT = Path(__file__).parents[2]


class BundledPresets(unittest.TestCase):
    def setUp(self):
        self.presets = json.loads((ROOT / 'CMakePresets.json').read_text())
        self.configure = {p['name']: p for p in self.presets['configurePresets']}
        self.build = {p['name']: p for p in self.presets['buildPresets']}
        self.inputs = (ROOT / 'cmake' / 'Inputs.cmake').read_text()

    def test_dev_and_stable_presets_exist_and_do_not_use_homebrew(self):
        for name in ('dev', 'stable'):
            with self.subTest(preset=name):
                self.assertIn(name, self.configure)
                self.assertIn(name, self.build)
                self.assertEqual(self.build[name]['configurePreset'], name)
                preset = self.configure[name]
                self.assertEqual(preset['cacheVariables']['CLANKERD_HOMEBREW'], 'OFF')
                self.assertNotEqual(preset.get('binaryDir'), self.configure['homebrew'].get('binaryDir'))

    def test_dev_and_stable_channels_and_artifact_dirs(self):
        self.assertEqual(self.configure['default']['cacheVariables']['CLANKERD_INTERNAL_CHANNEL'], 'dev')
        self.assertEqual(self.configure['dev']['cacheVariables']['CLANKERD_INTERNAL_CHANNEL'], 'dev')
        self.assertEqual(self.configure['stable']['cacheVariables']['CLANKERD_INTERNAL_CHANNEL'], 'stable')
        dev_artifact = self.configure['dev']['cacheVariables']['CLANKERD_ARTIFACT_DIR']
        stable_artifact = self.configure['stable']['cacheVariables']['CLANKERD_ARTIFACT_DIR']
        self.assertNotEqual(dev_artifact, stable_artifact)
        self.assertTrue(dev_artifact.endswith('build/artifact-dev'), dev_artifact)
        self.assertTrue(stable_artifact.endswith('build/artifact-stable'), stable_artifact)

    def test_homebrew_preset_stays_available(self):
        self.assertEqual(self.configure['homebrew']['cacheVariables']['CLANKERD_HOMEBREW'], 'ON')

    def pin(self, name, field):
        match = re.search(rf'set\({name}_{field} "([^"]*)"\)', self.inputs)
        self.assertIsNotNone(match, f'{name}_{field} pin missing')
        return match.group(1)

    def test_bundled_library_pins_match_brew(self):
        self.assertEqual(self.pin('libkrun', 'VERSION'), '1.19.8')
        self.assertEqual(self.pin('libkrun', 'URL'),
                         'https://github.com/containers/libkrun/archive/refs/tags/v1.19.8.tar.gz')
        self.assertEqual(self.pin('libkrun', 'SHA256'),
                         '8896c71117462f868f41d26efd157c3270091814eaab3af27ca70c6857a85eb2')
        self.assertEqual(self.pin('libkrunfw', 'VERSION'), '5.6.4')
        self.assertEqual(self.pin('libkrunfw', 'URL'),
                         'https://github.com/containers/libkrunfw/releases/download/v5.6.4/libkrunfw-prebuilt-aarch64.tgz')
        self.assertEqual(self.pin('libkrunfw', 'SHA256'),
                         'db126ed9775e0f92fc910a90a8b7ff52bdf55644b5edc75977115f81603e48c9')
        self.assertIn('libkrun', self.inputs)
        self.assertIn('libkrunfw', self.inputs)


if __name__ == '__main__':
    unittest.main()
