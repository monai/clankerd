"""Pure helpers of cmake/scripts/verify-package.py.

Seam: the functions that name assets, substitute the checked-in expected
list, and classify Mach-O files. The macOS checks themselves run in
verify-package against real archives.
"""
import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).parents[2]
SPEC = importlib.util.spec_from_file_location(
    "verify_package", ROOT / "cmake" / "scripts" / "verify-package.py"
)
vp = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(vp)


class AssetNaming(unittest.TestCase):
    def test_stable_asset_uses_version_only(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n')
            self.assertEqual(
                vp.asset_base("stable", Path(d)), "clankerd-0.1.0-aarch64-apple-darwin"
            )

    def test_dev_asset_carries_commit(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n')
            Path(d, ".synced-from").write_text("abc1234\n")
            self.assertEqual(
                vp.asset_base("dev", Path(d)),
                "clankerd-dev-0.1.0-gabc1234-aarch64-apple-darwin",
            )

    def test_expected_assets_are_exactly_three(self):
        self.assertEqual(
            vp.expected_asset_names("clankerd-0.1.0-aarch64-apple-darwin"),
            {
                "clankerd-0.1.0-aarch64-apple-darwin.tar.gz",
                "clankerd-0.1.0-aarch64-apple-darwin.tar.gz.sha256",
                "sha256.sum",
            },
        )


class ExpectedList(unittest.TestCase):
    def test_substitution_uses_channel_names(self):
        template = "bin/__CLI__\nlibexec/__DIR__/clankerd-vmspawn\nshare/__DIR__/launchd/__LABEL__.plist\n"
        self.assertEqual(
            vp.substitute_expected(template, "dev"),
            "bin/vmctl-dev\nlibexec/clankerd-dev/clankerd-vmspawn\n"
            "share/clankerd-dev/launchd/io.clankerd.network.dev.plist\n",
        )
        self.assertEqual(
            vp.substitute_expected(template, "stable").splitlines()[0], "bin/vmctl"
        )

    def test_file_only_drops_directory_entries(self):
        self.assertEqual(
            vp.file_only(["", "bin/", "bin/vmctl", "lib/x.dylib"]),
            ["bin/vmctl", "lib/x.dylib"],
        )

    def test_channels_are_disjoint(self):
        stable = vp.file_only(
            vp.substitute_expected(
                "bin/__CLI__\nbin/__MCP__\nlibexec/__DIR__/clankerd-vmspawn\n",
                "stable",
            ).splitlines()
        )
        dev = vp.file_only(
            vp.substitute_expected(
                "bin/__CLI__\nbin/__MCP__\nlibexec/__DIR__/clankerd-vmspawn\n",
                "dev",
            ).splitlines()
        )
        self.assertEqual(set(stable) & set(dev), set())


class MachOHelpers(unittest.TestCase):
    def test_dylib_identifier_strips_version(self):
        self.assertEqual(vp.macho_identifier("libkrun.1.dylib"), "libkrun")
        self.assertEqual(vp.macho_identifier("libkrunfw.5.dylib"), "libkrunfw")

    def test_executable_identifier_is_its_name(self):
        self.assertEqual(vp.macho_identifier("vmctl-dev"), "vmctl-dev")
        self.assertEqual(vp.macho_identifier("clankerd-vmspawn"), "clankerd-vmspawn")

    def test_sha256_sum_parsing(self):
        parsed = vp.parse_sha256_sum("abc  file.tar.gz\ndef  file.tar.gz.sha256\n")
        self.assertEqual(
            parsed, [("abc", "file.tar.gz"), ("def", "file.tar.gz.sha256")]
        )


if __name__ == "__main__":
    unittest.main()
