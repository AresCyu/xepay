# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Ports, Docker, systemd, packaging and the stand-alone fuzz and bench crates."""

import re
import unittest

from tests.src.repo.common import (BIN_NAMES, RELEASE_ARCHIVES, ROOT, const_u16, exists, read, tomllib,
                               yaml)

P2P_PORTS = {"main": "DEFAULT_PORT_MAIN", "test": "DEFAULT_PORT_TEST", "regtest": "DEFAULT_PORT_REGTEST"}
RPC_PORTS = {"main": "DEFAULT_RPC_PORT_MAIN", "test": "DEFAULT_RPC_PORT_TEST",
             "regtest": "DEFAULT_RPC_PORT_REGTEST"}


def rpc_port_numbers():
    return {const_u16(name) for name in RPC_PORTS.values()}


class PortTests(unittest.TestCase):
    def test_docs_list_the_real_ports(self):
        text = read("docs/GETTING_STARTED.md") + read("docs/SPECIFICATION.md")
        for name in list(P2P_PORTS.values()) + list(RPC_PORTS.values()):
            self.assertIn(str(const_u16(name)), text, "%s (%d) is not documented" % (name, const_u16(name)))

    def test_dockerfiles_expose_only_the_p2p_port(self):
        for path in ("Dockerfile", "docker/Dockerfile.alpine"):
            exposed = {int(p) for p in re.findall(r"^EXPOSE\s+(\d+)", read(path), re.M)}
            self.assertEqual(exposed, {const_u16("DEFAULT_PORT_MAIN")}, path)

    def test_compose_files_do_not_publish_the_rpc_port(self):
        rpc = rpc_port_numbers()
        for path in ("docker-compose.yml", "docker/docker-compose.testnet.yml",
                     "docker/docker-compose.regtest.yml"):
            for published in re.findall(r'^\s*-\s*"?(\d+):(\d+)"?\s*$', read(path), re.M):
                for number in published:
                    self.assertNotIn(int(number), rpc, "%s publishes an RPC port" % path)

    def test_compose_ports_match_the_network(self):
        main = const_u16("DEFAULT_PORT_MAIN")
        self.assertIn('"%d:%d"' % (main, main), read("docker-compose.yml"))
        test_port = const_u16("DEFAULT_PORT_TEST")
        text = read("docker/docker-compose.testnet.yml")
        self.assertIn('"%d:%d"' % (test_port, test_port), text)
        self.assertIn("-port=%d" % test_port, text)

    def test_conf_example_ports_are_the_defaults(self):
        text = read("contrib/xepay.conf.example")
        self.assertIn("mainnet %d" % const_u16("DEFAULT_PORT_MAIN"), text)
        self.assertIn("#rpcport=%d" % const_u16("DEFAULT_RPC_PORT_MAIN"), text)
        self.assertIn("#port=%d" % const_u16("DEFAULT_PORT_MAIN"), text)


class ConfigExampleTests(unittest.TestCase):
    def supported_keys(self):
        source = read("node/src/config.rs")
        body = source[source.index("pub fn apply_key"):source.index("pub fn save_default")]
        return set(re.findall(r'^\s*"([a-z]+)"\s*(?:=>|\|)', body, re.M))

    def test_example_uses_only_keys_the_node_reads(self):
        supported = self.supported_keys()
        self.assertIn("rpcport", supported)
        used = set(re.findall(r"^#?([a-z]+)=", read("contrib/xepay.conf.example"), re.M))
        self.assertTrue(used)
        self.assertEqual(used - supported, set(), "keys in the example that config.rs does not read")

    def test_example_keeps_rpc_on_localhost_and_without_a_real_password(self):
        text = read("contrib/xepay.conf.example")
        self.assertIn("#rpcbind=127.0.0.1", text)
        self.assertNotRegex(text, r"(?m)^rpcpassword=(?!CHANGE_ME)")
        self.assertNotRegex(text, r"(?m)^rpcbind=0\.0\.0\.0")


class SystemdTests(unittest.TestCase):
    def setUp(self):
        self.unit = read("contrib/systemd/xepayd.service")

    def test_sections(self):
        for section in ("[Unit]", "[Service]", "[Install]"):
            self.assertIn(section, self.unit)

    def test_runs_the_node_in_the_foreground_as_a_dedicated_user(self):
        exec_start = re.search(r"(?m)^ExecStart=(.+)$", self.unit).group(1)
        self.assertTrue(exec_start.split()[0].endswith("/xepayd"))
        self.assertNotIn("-daemon", exec_start)
        self.assertRegex(self.unit, r"(?m)^Type=simple$")
        self.assertRegex(self.unit, r"(?m)^User=xepay$")

    def test_data_directory_is_writable_and_matches(self):
        datadir = re.search(r"-datadir=(\S+)", self.unit).group(1)
        self.assertIn("ReadWritePaths=%s" % datadir, self.unit)

    def test_clean_shutdown_time(self):
        seconds = int(re.search(r"(?m)^TimeoutStopSec=(\d+)$", self.unit).group(1))
        self.assertGreaterEqual(seconds, 60)

    def test_packagers_rewrite_the_binary_path(self):
        self.assertIn("/usr/local/bin/", self.unit)
        for path in ("packaging/src/deb/build-deb.sh", "packaging/src/rpm/xepay.spec"):
            self.assertIn("/usr/local/bin/", read(path), path)


class DockerTests(unittest.TestCase):
    def test_images_run_as_a_normal_user_and_start_the_node(self):
        for path in ("Dockerfile", "docker/Dockerfile.alpine"):
            text = read(path)
            self.assertRegex(text, r"(?m)^USER xepay$", path)
            self.assertRegex(text, r'(?m)^ENTRYPOINT \["xepayd"\]$', path)
            self.assertIn("XEPC_DATADIR=/data", text, path)
            self.assertIn("--locked", text, path)

    def test_images_copy_every_binary(self):
        for path in ("Dockerfile", "docker/Dockerfile.alpine"):
            text = read(path)
            for name in BIN_NAMES:
                self.assertIn("target/release/%s" % name, text, "%s does not copy %s" % (path, name))

    def test_binaries_exist_in_the_sources(self):
        self.assertTrue(exists("cmd/src/xepay.rs"))
        for name in ("xepayd", "xepay-miner", "xepay-genesis"):
            self.assertTrue(exists("cmd/src/%s.rs" % name), name)

    def test_healthcheck_file_is_used_and_not_ignored(self):
        self.assertIn("docker/healthcheck.sh", read("docker/Dockerfile.alpine"))
        ignored = read(".dockerignore").splitlines()
        self.assertNotIn("docker/", ignored)
        self.assertNotIn("docker", ignored)
        self.assertNotIn("Cargo.lock", ignored)

    def test_dockerignore_keeps_build_inputs(self):
        ignored = [line.strip() for line in read(".dockerignore").splitlines()]
        for needed in ("src/", "core/", "crypto/", "Cargo.toml", "Cargo.lock"):
            self.assertNotIn(needed, ignored, "%s is needed by the build" % needed)
        self.assertIn("target/", ignored)

    @unittest.skipIf(yaml is None, "PyYAML is not installed")
    def test_main_compose_file(self):
        data = yaml.safe_load(read("docker-compose.yml"))
        service = data["services"]["xepayd"]
        self.assertIn("xepay-data:/data", service["volumes"])
        self.assertEqual(service["environment"]["XEPC_DATADIR"], "/data")
        self.assertIn("xepay-data", data["volumes"])

    @unittest.skipIf(yaml is None, "PyYAML is not installed")
    def test_other_compose_files_use_their_own_volume(self):
        names = set()
        for path in ("docker-compose.yml", "docker/docker-compose.testnet.yml",
                     "docker/docker-compose.regtest.yml"):
            names.update(yaml.safe_load(read(path))["volumes"].keys())
        self.assertEqual(len(names), 3, "the networks must not share a data volume")


class PackagingTests(unittest.TestCase):
    PLACEHOLDERS = ["@SHA256_LINUX_X64@", "@SHA256_LINUX_ARM64@", "@SHA256_MACOS_X64@",
                    "@SHA256_MACOS_ARM64@", "@SHA256_WINDOWS_X64@"]

    def test_checksum_script_knows_every_placeholder_it_must_fill(self):
        script = read("packaging/src/update-checksums.sh")
        files = (read("packaging/src/homebrew/xepay.rb") + read("packaging/src/scoop/xepay.json")
                 + read("packaging/src/winget/XepayProject.Xepay.installer.yaml"))
        for placeholder in set(re.findall(r"@SHA256_[A-Z0-9_]+@", files)):
            self.assertIn(placeholder, script, "%s is never replaced" % placeholder)

    def test_no_invented_checksums(self):
        """Until the release exists every hash must still be a placeholder, not a made-up value."""
        for path in ("packaging/src/homebrew/xepay.rb", "packaging/src/scoop/xepay.json",
                     "packaging/src/winget/XepayProject.Xepay.installer.yaml"):
            self.assertNotRegex(read(path), r"[0-9a-f]{64}", "%s holds a real-looking hash" % path)

    def test_archive_names_match_the_release_workflow(self):
        text = "\n".join(read(p) for p in ("packaging/src/update-checksums.sh", "packaging/src/homebrew/xepay.rb",
                                           "packaging/src/scoop/xepay.json"))
        for archive in RELEASE_ARCHIVES:
            self.assertIn(archive.split(".")[0], text, archive)
        workflow = ".github/workflows/release.yml"
        if exists(workflow):
            for archive in RELEASE_ARCHIVES:
                self.assertIn(archive, read(workflow), "release.yml does not build %s" % archive)

    def test_package_scripts_use_files_that_exist(self):
        for path in ("contrib/systemd/xepayd.service", "contrib/xepay.conf.example", "LICENSE"):
            self.assertTrue(exists(path), path)
        deb = read("packaging/src/deb/build-deb.sh")
        for name in BIN_NAMES:
            self.assertIn(name, deb)
        for path in ("packaging/src/deb/control.in", "packaging/src/deb/postinst", "packaging/src/deb/prerm"):
            self.assertTrue(exists(path), path)

    def test_packages_never_remove_the_wallet_directory(self):
        for path in ("packaging/src/deb/postinst", "packaging/src/deb/prerm", "packaging/src/rpm/xepay.spec"):
            text = read(path)
            self.assertNotRegex(text, r"rm\s+-[a-z]*r[a-z]*f?\s+\S*/var/lib/xepay", path)
            self.assertNotIn("userdel", text, path)

    def test_services_are_not_started_automatically_by_the_deb(self):
        text = read("packaging/src/deb/postinst")
        self.assertNotIn("enable", text.replace("systemctl enable --now xepayd\"", ""))
        self.assertNotIn("systemctl start", text)

    def test_control_file_placeholders(self):
        control = read("packaging/src/deb/control.in")
        for field in ("Package: xepay", "Version: @VERSION@", "Architecture: @ARCH@"):
            self.assertIn(field, control)

    def test_homebrew_formula_installs_all_binaries(self):
        formula = read("packaging/src/homebrew/xepay.rb")
        for name in BIN_NAMES:
            self.assertIn('"%s"' % name, formula)

    def test_scoop_manifest_lists_all_binaries(self):
        import json
        manifest = json.loads(read("packaging/src/scoop/xepay.json"))
        self.assertEqual(sorted(manifest["bin"]), sorted(n + ".exe" for n in BIN_NAMES))
        self.assertEqual(manifest["license"], "Apache-2.0")


@unittest.skipIf(tomllib is None, "Python 3.11 or newer is needed (tomllib)")
class StandaloneCrateTests(unittest.TestCase):
    def test_workspace_excludes_fuzz_and_benches(self):
        workspace = tomllib.loads(read("Cargo.toml"))["workspace"]
        self.assertEqual(set(workspace.get("exclude", [])), {"fuzz", "benches", "db", "crypto/src/ed25519-dalek", "crypto/src/curve25519-dalek", "crypto/src/curve25519-derive"})
        self.assertNotIn("fuzz", workspace["members"])
        self.assertNotIn("benches", workspace["members"])

    def test_standalone_crates_have_their_own_workspace(self):
        for path in ("fuzz/Cargo.toml", "benches/Cargo.toml"):
            data = tomllib.loads(read(path))
            self.assertIn("workspace", data, "%s needs its own [workspace]" % path)
            self.assertFalse(data["package"].get("publish", True), "%s must not be published" % path)

    def test_fuzz_targets_exist_and_are_registered(self):
        data = tomllib.loads(read("fuzz/Cargo.toml"))
        registered = {b["path"] for b in data["bin"]}
        on_disk = {"fuzz_targets/%s" % p.name for p in (ROOT / "fuzz/fuzz_targets").glob("*.rs")}
        self.assertEqual(registered, on_disk)
        for target in on_disk:
            self.assertIn("fuzz_target!", read("fuzz/" + target), target)

    def test_bench_files_are_registered(self):
        data = tomllib.loads(read("benches/Cargo.toml"))
        for bench in data["bench"]:
            self.assertTrue(exists("benches/" + bench["path"]), bench["path"])
            self.assertFalse(bench.get("harness", True), "Criterion needs harness = false")

    def test_fuzz_and_bench_crates_use_local_paths_only_for_project_crates(self):
        for path in ("fuzz/Cargo.toml", "benches/Cargo.toml"):
            data = tomllib.loads(read(path))
            self.assertEqual(data["dependencies"]["xepay"]["path"], "..")


if __name__ == "__main__":
    unittest.main()
