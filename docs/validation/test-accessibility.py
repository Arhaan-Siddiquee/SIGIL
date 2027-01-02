"""Run locally against SIGIL's static pages with a user-installed axe-core.
Install Python Playwright and Chromium, then npm install --no-save axe-core@4.14.1
in a temporary folder. Pass that folder's node_modules/axe-core/axe.min.js.
"""
import argparse
import os
from pathlib import Path

from playwright.sync_api import sync_playwright

parser = argparse.ArgumentParser()
parser.add_argument("axe", type=Path)
parser.add_argument("--website", type=Path, default=Path("website"))
args = parser.parse_args()
if not args.axe.is_file():
    parser.error("Pass the path to axe.min.js")
failed = False
with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=os.getenv("CHROMIUM"))
    for filename in ("index.html", "guide.html"):
        for width in (1440, 320):
            page = browser.new_page(viewport=dict(width=width, height=900), reduced_motion="reduce")
            page.route("https://**/*", lambda route: route.abort())
            page.goto((args.website / filename).resolve().as_uri())
            page.add_script_tag(path=args.axe)
            if filename == "index.html":
                page.wait_for_selector("#assets .download")
                page.locator("#verify summary").click()
            for os_name in (("windows", "macos", "linux") if filename == "index.html" else ("guide",)):
                if filename == "index.html":
                    page.locator(f"[data-os={os_name}]").click()
                for light in (False, True):
                    if page.evaluate("document.documentElement.classList.contains('light')") != light:
                        page.locator("button.theme").click()
                    assert page.evaluate("document.documentElement.classList.contains('light')") == light
                    results = page.evaluate("""async () => {
                      const result = await axe.run(document, {
                        runOnly: {type: 'tag', values: [
                          'wcag2a','wcag2aa','wcag21a','wcag21aa','wcag22aa','best-practice'
                        ]}
                      });
                      return {tested: result.passes.length, manual: result.incomplete.length,
                              violations: result.violations.map(v => ({
                                rule: v.id, count: v.nodes.length, samples: v.nodes.slice(0, 2)
                                    .map(n => [n.target, n.failureSummary])
                              }))};
                    }""")
                    print(filename, os_name, width, "light" if light else "dark", results, flush=True)
                    failed |= bool(results["violations"])
            page.close()
    browser.close()
if failed:
    raise SystemExit("Accessibility violations found")
