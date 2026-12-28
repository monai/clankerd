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
        template = "bin/__CLI__\nlibexec/__DIR__/__HELPER__\nshare/__DIR__/launchd/__LABEL__.plist\n"
        self.assertEqual(
            vp.substitute_expected(template, "dev"),
            "bin/vmctl-dev\nlibexec/clankerd-dev/clankerd-network-dev\n"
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


class BundleNaming(unittest.TestCase):
    def test_bundle_names_follow_channel(self):
        self.assertEqual(vp.app_bundle_name("stable"), "Roger Roger.app")
        self.assertEqual(vp.app_bundle_name("dev"), "Roger Roger Dev.app")

    def test_bundle_listing_excludes_guest_environment_and_is_sorted(self):
        with tempfile.TemporaryDirectory() as d:
            app = Path(d) / "Roger Roger.app"
            for relative in (
                "Contents/Resources/guest-management-environment/bin/ash",
                "Contents/Resources/launchd/io.clankerd.network.plist",
                "Contents/Frameworks/libkrun.1.dylib",
                "Contents/Helpers/vmctl",
            ):
                path = app / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("x")
            self.assertEqual(
                vp.bundle_file_listing(app),
                [
                    "Contents/Frameworks/libkrun.1.dylib",
                    "Contents/Helpers/vmctl",
                    "Contents/Resources/launchd/io.clankerd.network.plist",
                ],
            )

    def test_checked_in_bundle_list_matches_channel_names(self):
        template = (ROOT / "cmake" / "expected-bundle.txt").read_text()
        self.assertEqual(
            sorted(vp.substitute_expected(template, "stable").splitlines()),
            [
                "Contents/Frameworks/libkrun.1.dylib",
                "Contents/Frameworks/libkrunfw.5.dylib",
                "Contents/Helpers/clankerd-mcp",
                "Contents/Helpers/clankerd-network",
                "Contents/Helpers/clankerd-vmspawn",
                "Contents/Helpers/vmctl",
                "Contents/Resources/launchd/io.clankerd.network.plist",
            ],
        )
        self.assertEqual(
            sorted(vp.substitute_expected(template, "dev").splitlines()),
            [
                "Contents/Frameworks/libkrun.1.dylib",
                "Contents/Frameworks/libkrunfw.5.dylib",
                "Contents/Helpers/clankerd-mcp-dev",
                "Contents/Helpers/clankerd-network-dev",
                "Contents/Helpers/clankerd-vmspawn",
                "Contents/Helpers/vmctl-dev",
                "Contents/Resources/launchd/io.clankerd.network.dev.plist",
            ],
        )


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


class ChannelIdentities(unittest.TestCase):
    def test_helper_program_log_and_bundle_id_follow_channel(self):
        self.assertEqual(vp.helper_program("stable"), "clankerd-network")
        self.assertEqual(vp.helper_program("dev"), "clankerd-network-dev")
        self.assertEqual(vp.helper_log("stable"), "clankerd-network.log")
        self.assertEqual(vp.helper_log("dev"), "clankerd-network-dev.log")
        self.assertEqual(vp.roger_roger_bundle_id("stable"), "io.clankerd.rogerroger")
        self.assertEqual(vp.roger_roger_bundle_id("dev"), "io.clankerd.rogerroger.dev")

    def test_first_pool_subnet_and_range_are_disjoint_per_channel(self):
        self.assertEqual(vp.first_pool_subnet("stable"), "192.168.65.0/24")
        self.assertEqual(vp.first_pool_subnet("dev"), "192.168.160.0/24")
        self.assertEqual(vp.pool_range("stable"), (65, 127))
        self.assertEqual(vp.pool_range("dev"), (160, 223))
        self.assertTrue(vp.subnet_in_pool("192.168.65.0/24", "stable"))
        self.assertTrue(vp.subnet_in_pool("192.168.223.0/24", "dev"))
        self.assertFalse(vp.subnet_in_pool("192.168.160.0/24", "stable"))
        self.assertFalse(vp.subnet_in_pool("192.168.65.0/24", "dev"))
        self.assertFalse(vp.subnet_in_pool("10.0.0.0/8", "stable"))

    def test_version_output_names_program_version_and_channel(self):
        self.assertTrue(vp.version_output_ok("vmctl 0.1.0 (stable)\n", "stable", "0.1.0"))
        self.assertTrue(vp.version_output_ok("vmctl-dev 0.1.0 (dev)\n", "dev", "0.1.0"))
        self.assertFalse(vp.version_output_ok("vmctl-dev 0.1.0 (dev)\n", "stable", "0.1.0"))
        self.assertFalse(vp.version_output_ok("vmctl 9.9.9 (stable)\n", "stable", "0.1.0"))

    def test_weak_check_count(self):
        self.assertEqual(vp.count_weak_check_lines("weak caller check: x\nrejected\n"), 1)
        self.assertEqual(vp.count_weak_check_lines("weak caller check\nweak caller check\n"), 2)
        self.assertEqual(vp.count_weak_check_lines(""), 0)

    def test_default_state_dir_is_channel_named_under_home(self):
        from pathlib import Path
        self.assertEqual(
            vp.default_state_dir(Path("/home/test"), "clankerd-dev"),
            Path("/home/test/Library/Application Support/clankerd-dev"),
        )

    def test_names_from_json_list(self):
        self.assertEqual(
            vp.names_from_json_list('[{"name": "a"}, {"name": "b"}]'), ["a", "b"]
        )
        self.assertEqual(vp.names_from_json_list("not json"), [])
        self.assertEqual(vp.names_from_json_list('{"name": "a"}'), [])


if __name__ == "__main__":
    unittest.main()
