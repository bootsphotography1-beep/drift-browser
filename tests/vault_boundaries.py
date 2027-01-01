"""Guard the production seams where a second password path used to exist."""
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "src"


class VaultBoundaries(unittest.TestCase):
    def test_native_login_store_has_no_password_writer(self):
        journal = (ROOT / "desktop/import/store/journal.rs").read_text("utf8")
        self.assertNotIn("store_password(", journal, "Legacy login writer still connected")

    def test_no_cleartext_fill_or_reveal_script(self):
        source = "".join((ROOT / f"desktop/{module}/mod.rs").read_text("utf8")
                         for module in ["passwords", "locker"])
        for token in ["window.revealLogin(", "quoted(password)", 'window.vaultSecret(']:
            self.assertFalse(token in source, f"Cleartext script sink {token}")

    def test_password_editor_does_not_accept_secrets_over_ipc(self):
        actions = (ROOT / "desktop/locker/mod.rs").read_text("utf8").split("enum Action {")[1].split("\n}")[0]
        for action in ["AddLogin", "EditLogin"]:
            self.assertNotIn("Secret", actions.split(action + "(")[1].split("),\n")[0])

    def test_reveal_cannot_use_the_windows_edit_clipboard(self):
        ui = (ROOT / "desktop/locker/prompt.rs").read_text("utf8")
        self.assertFalse("ES_READONLY" in ui)
        self.assertIn("ES_PASSWORD", ui)

    def test_import_invalidates_empty_site_results(self):
        ui = (ROOT / "desktop/locker/mod.rs").read_text("utf8")
        self.assertFalse("locker.bare" in ui)

    def test_only_missing_enrollment_can_offer_account_fallback(self):
        code = (ROOT / "vault/windows.rs").read_text("utf8")
        self.assertIn("account::verify", code, "Primary vault has no account fallback")


if __name__ == "__main__":
    unittest.main()
