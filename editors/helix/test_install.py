import os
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

    def test_symlink_languages_toml_uses_resolved_parent_dir(self):
        with tempfile.TemporaryDirectory() as config_dir, tempfile.TemporaryDirectory() as target_dir:
            target = pathlib.Path(target_dir) / "real-languages.toml"
            target.write_text('[[language]]\nname = "rust"\n', encoding="utf-8")
            symlink_path = pathlib.Path(config_dir) / "languages.toml"
            os.symlink(target, symlink_path)

            seen_dirs = []
            orig_ntf = install.tempfile.NamedTemporaryFile

            def spy_ntf(*args, **kwargs):
                seen_dirs.append(pathlib.Path(kwargs["dir"]).resolve())
                return orig_ntf(*args, **kwargs)

            with (
                patch.object(install, "HELIX_CONFIG_DIR", pathlib.Path(config_dir)),
                patch.object(install, "HELIX_LANGUAGES_TOML", symlink_path),
                patch.object(install.tempfile, "NamedTemporaryFile", side_effect=spy_ntf),
            ):
                status = install.ensure_languages_toml()

            self.assertEqual(status, "added")
            self.assertEqual(seen_dirs, [target.parent.resolve()])
            self.assertTrue(symlink_path.is_symlink())
            self.assertIn('name = "aoclang"', target.read_text(encoding="utf-8"))

    def test_compile_grammar_and_highlights_order(self):
        with tempfile.TemporaryDirectory() as d:
            grammars_dir = pathlib.Path(d) / "grammars"
            queries_dir = pathlib.Path(d) / "queries"
            with (
                patch.object(install, "HELIX_GRAMMARS_DIR", grammars_dir),
                patch.object(install, "HELIX_QUERIES_DIR", queries_dir),
            ):
                out_so = install.compile_grammar()
                self.assertTrue(out_so.is_file())
                dest_q = install.install_queries()
                q_text = dest_q.read_text(encoding="utf-8")
                self.assertLess(
                    q_text.index("((identifier) @type"),
                    q_text.index("((identifier) @constant"),
                )
