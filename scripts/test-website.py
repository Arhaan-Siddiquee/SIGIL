"""Exercise deployed site, pinned downloads, image tabs, themes and keyboard navigation.
Install Python Playwright and Chromium. An optional CHROMIUM points at a local build.
"""
from pathlib import Path
from urllib.parse import urljoin
import hashlib
import json
import os
import sys
from playwright.sync_api import sync_playwright

base = sys.argv[1] if len(sys.argv) > 1 else 'https://sigil-editor.vercel.app/'
pin = Path('website/releases.js').read_text().strip().removeprefix("window.sigilRelease = ").removesuffix(";")
published = json.loads(pin)
assert published and published['assets']
expected = {a['browser_download_url']: a for a in published['assets']}
launch = {}
if os.environ.get("CHROMIUM"):
    launch["executable_path"] = os.environ["CHROMIUM"]
if os.environ.get("HTTPS_PROXY"):
    launch["proxy"] = {"server": os.environ['HTTPS_PROXY']}

with sync_playwright() as p:
    browser = p.chromium.launch(**launch)
    for width in (1440, 390, 768, 320):
        page = browser.new_page(viewport=dict(width=width, height=900), reduced_motion="reduce",
                                ignore_https_errors=os.getenv("TEST_LOCAL_PROXY") == "1")
        errors = []
        page.on('pageerror', lambda error: errors.append(str(error)))
        # Verify the site continues to work even without GitHub API access.
        page.route("https://api.github.com/**", lambda route: route.abort())
        assert page.goto(base, wait_until='load').status == 200
        page.locator('.skip').focus()
        page.keyboard.press("Enter")
        assert page.url.endswith("#main")
        for shot in ('search', 'palette', 'editor'):
            page.locator(f'[data-shot={shot}]').click()
            page.wait_for_function('s => {const im = document.querySelector("#shot"); return im.complete && im.naturalWidth > 0 && im.src.endsWith(s+".webp")}', arg=shot)
        page.locator('.theme').click()
        assert 'light' in page.locator('html').get_attribute('class')
        seen = set()
        for platform in ('windows', 'linux', 'macos'):
            page.locator(f'[data-os={platform}]').click()
            assert page.locator(f'[data-os={platform}]').get_attribute("aria-pressed") == "true"
            for row in page.locator('#assets .asset').all():
                link = row.locator('a.download')
                href = link.get_attribute('href')
                assert href in expected and href not in seen
                item = expected[href]
                assert f"-{platform}-" in item["name"]
                assert item['digest'].removeprefix("sha256:") in row.inner_text()
                seen.add(href)
                if width == 1440 and item['name'].endswith("-setup.exe") and os.getenv("CHECK_DOWNLOAD"):
                    with page.expect_download(timeout=100000) as pending:
                        link.click()
                    download = pending.value
                    assert download.suggested_filename == item["name"]
                    with download.path().open("rb") as f:
                        assert "sha256:" + hashlib.file_digest(f, "sha256").hexdigest() == item["digest"]
                    print("Browser download matched the Windows installer checksum", flush=True)
            assert page.evaluate('document.documentElement.scrollWidth') <= width
        assert seen == set(expected)
        page.locator('nav a[href="guide.html"]').click()
        page.wait_for_selector('#install')
        assert page.url == urljoin(base, 'guide.html')
        assert page.evaluate('document.documentElement.scrollWidth') <= width
        assert not errors, errors
        print(f'{width}px: verified {len(seen)} package links and guide', flush=True)
        page.close()
    browser.close()
