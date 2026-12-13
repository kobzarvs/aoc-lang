import tempfile
import unittest
from pathlib import Path
import sys

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import build
import lint


class KbToolsRegressionTests(unittest.TestCase):
    def test_204_stats_links_include_file_path(self) -> None:
        stats = (TOOLS_DIR.parent / "stats.md").read_text(encoding="utf-8")
        # Neither bare BASE nor bare BASE) should appear in stats.md
        self.assertNotIn(f"({build.BASE})", stats)

    def test_205_auto_regex_accepts_trailing_whitespace_and_impl_for(self) -> None:
        self.assertIsNotNone(
            build.AUTO.search("<!-- AUTO:code:math::gcd -->   \nfoo\n<!-- /AUTO -->")
        )
        src = build.rust_source("math", "LatticeArea")
        self.assertIn("impl From<i128> for LatticeArea", src)

    def test_206_lint_catches_unclosed_and_malformed_html_comments(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "sample.md"
            p.write_text("<!-- unclosed comment\n", encoding="utf-8")
            self.assertTrue(any("подозрительный маркер" in e for e in lint.lint(p)))

            p.write_text(
                "<!-- AUTO:code:math::gcd --> <!-- broken\n<!-- /AUTO -->\n",
                encoding="utf-8",
            )
            self.assertTrue(any("подозрительный маркер" in e for e in lint.lint(p)))

            p.write_text(
                "<!-- AUTO:code:math::gcd -->\n```rust\nfn gcd() {}\n```\n<!-- /AUTO -->\n",
                encoding="utf-8",
            )
            self.assertFalse(any("подозрительный маркер" in e for e in lint.lint(p)))


if __name__ == "__main__":
    unittest.main()
