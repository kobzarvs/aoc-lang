import pathlib
import tempfile
import unittest
from unittest.mock import patch
import install


class ConfigTest(unittest.TestCase):
    def test_existing_settings(self):
        with tempfile.TemporaryDirectory() as d:
            config = pathlib.Path(d) / "languages.toml"
            with patch.object(install, "HELIX_CONFIG_DIR", config.parent), patch.object(install, "HELIX_LANGUAGES_TOML", config):
                for quote in ("'", '"'):
                    text = f"[language-server.{quote}aoclang-lsp{quote}]\ncommand = 'custom'\n[[language]]\n'name' = 'aoclang'\nroots = ['mine']\n"
                    config.write_text(text)
                    install.ensure_languages_toml()
                    updated = config.read_text()
                    self.assertIn("roots = ['mine']", updated)
                    self.assertIn("command = 'custom'", updated)
                    self.assertEqual(updated.count("[[language]]"), 1)
                    self.assertEqual(install.ensure_languages_toml(), "unchanged")
                config.write_text("invalid = [")
                with self.assertRaises(ValueError):
                    install.ensure_languages_toml()
                self.assertEqual(config.read_text(), "invalid = [")
