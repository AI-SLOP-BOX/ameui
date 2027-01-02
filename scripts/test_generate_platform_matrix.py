import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate_platform_matrix as matrix


class PlatformMatrixTests(unittest.TestCase):
    def write(self, root: Path, rel: str, text: str) -> None:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def test_classifies_from_source_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write(
                root,
                "src/platform/native_mod.rs",
                """
pub struct NoopNativeBackend;
#[cfg(target_os = "ios")]
fn native() { unsafe { let _ = objc2::msg_send![obj, foo]; } }
pub fn register_host_native_backend() {}
""",
            )
            self.write(
                root,
                "src/platform/cli_mod.rs",
                """
pub struct NoopCliBackend;
#[cfg(target_os = "linux")]
fn open() { let _ = std::process::Command::new("xdg-open"); }
""",
            )
            self.write(
                root,
                "src/platform/bridge_mod.rs",
                """
pub struct NoopBridgeBackend;
pub fn register_host_bridge_backend() {}
""",
            )
            self.write(
                root,
                "src/platform/stub_mod.rs",
                "pub struct NoopStubBackend;\n",
            )
            built = matrix.build_matrix(root)
            modules = built["modules"]
            self.assertEqual(modules["native_mod"]["targets"]["ios"], "native")
            self.assertEqual(modules["native_mod"]["targets"]["linux"], "bridge")
            self.assertEqual(modules["cli_mod"]["targets"]["linux"], "cli")
            self.assertEqual(modules["cli_mod"]["targets"]["windows"], "stub")
            self.assertEqual(modules["bridge_mod"]["targets"]["wasm32"], "bridge")
            self.assertEqual(modules["stub_mod"]["targets"]["macos"], "stub")
            for entry in modules.values():
                self.assertEqual(set(entry["targets"]), set(matrix.TARGETS))

    def test_cfg_scopes_cli_evidence_per_target(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write(
                root,
                "src/platform/xdg_portal.rs",
                """
pub struct NoopXdgPortalBackend;
pub fn open() { let _ = super::cli_runner::CliCommand::new("gdbus"); }
""",
            )
            self.write(
                root,
                "src/platform/timezone.rs",
                """
pub struct NoopTimezoneBackend;
#[cfg(unix)]
fn offset() { let _ = super::cli_runner::CliCommand::new("date"); }
#[cfg(not(unix))]
fn offset() -> Option<i32> { None }
""",
            )
            built = matrix.build_matrix(root)
            portal = built["modules"]["xdg_portal"]["targets"]
            self.assertEqual(portal["linux"], "cli")
            for target in ("ios", "android", "windows"):
                self.assertNotEqual(portal[target], "cli")
            timezone = built["modules"]["timezone"]["targets"]
            self.assertEqual(timezone["linux"], "cli")
            self.assertEqual(timezone["macos"], "cli")
            self.assertEqual(timezone["ios"], "stub")
            self.assertEqual(timezone["windows"], "stub")

    def test_repository_matrix_has_no_ios_cli_entries(self):
        repo_root = Path(__file__).resolve().parent.parent
        built = matrix.build_matrix(repo_root)
        ios_cli = [
            module
            for module, entry in built["modules"].items()
            if entry["targets"]["ios"] == "cli"
        ]
        self.assertEqual(ios_cli, [])
        self.assertNotEqual(
            built["modules"]["xdg_portal"]["targets"]["ios"], "cli"
        )

    def test_scans_platform_contracts_crate(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write(
                root,
                "crates/ameui-platform-contracts/src/window_shadow.rs",
                "pub struct NoopWindowShadowBackend;\n",
            )
            built = matrix.build_matrix(root)
            self.assertIn("window_shadow", built["modules"])
            self.assertEqual(built["modules"]["window_shadow"]["targets"]["linux"], "stub")

    def test_generate_and_check_detects_drift(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write(root, "src/platform/stub_mod.rs", "pub struct NoopStubBackend;\n")
            self.write(root, "docs/platform-embedding.md", "# Embedding\n\n## Contract stability\n")
            self.assertEqual(matrix.main(["--root", str(root)]), 0)
            self.assertEqual(matrix.main(["--root", str(root), "--check"]), 0)
            self.assertIn(
                "| `stub_mod` |",
                (root / "docs" / "platform-embedding.md").read_text(encoding="utf-8"),
            )
            self.write(
                root,
                "src/platform/new_mod.rs",
                "pub struct NoopNewBackend;\n",
            )
            self.assertEqual(matrix.main(["--root", str(root), "--check"]), 1)


if __name__ == "__main__":
    unittest.main()
