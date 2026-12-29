"""Exercise deployed site, pinned downloads, image tabs, themes and keyboard navigation.
Install Python Playwright and Chromium. An optional CHROMIUM points at a local build.
"""
from pathlib import Path
from urllib.parse import urljoin
import hashlib
import json
import os
import sys
import tempfile
from playwright.sync_api import sync_playwright

base = sys.argv[1] if len(sys.argv) > 1 else 'https://sigil-editor.vercel.app/'
pin = Path('website/releases.js').read_text().strip().removeprefix("window.sigilRelease = ").removesuffix(";")
published = json.loads(pin)
assert published and published['assets']
expected = {a['browser_download_url']: a for a in published['assets']}
if published['prerelease'] and not any(url.endswith('macos-aarch64.dmg') for url in expected):
    earlier = json.loads(Path('website/earlier.js').read_text().strip().removeprefix('window.sigilEarlier = ').removesuffix(';'))
    expected.update({a['browser_download_url']: a for a in earlier['assets']})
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
        if width == 1440:
            page.add_init_script("""Object.defineProperty(navigator, 'userAgentData', {value:{platform:'Windows'}});
            Object.defineProperty(navigator,'platform',{value:'Win32'});""")
        if width == 390:
            page.add_init_script("""Object.defineProperty(navigator,'userAgent',{value:'iPhone'});""")
        if width == 768:
            page.add_init_script("""Object.defineProperty(navigator, 'userAgentData', {value:{platform:'macOS'}});
            Object.defineProperty(navigator,'platform',{value:'MacIntel'});""")
        response = page.goto(base, wait_until='load')
        assert (base.startswith('file:') and not response) or response.status == 200
        assert published['tag_name'] in page.locator('#version').inner_text()
        assert page.locator('#release-notes').get_attribute('href') == published['html_url']
        first = page.locator('[data-os][aria-pressed=true]').get_attribute('data-os')
        if width == 1440:
            assert first == 'windows'
            assert page.locator('#alternatives').get_attribute('href') == '#download'
            assert page.locator('#caution').is_visible()
        elif width == 768:
            assert first == 'macos'
        if width != 1440:
            assert page.locator('#suggest').get_attribute('href') == '#download'
        page.locator('.skip').focus()
        page.keyboard.press("Enter")
        assert page.url.endswith("#main")
        page.locator('[data-shot=editor]').focus()
        page.keyboard.press('ArrowRight')
        assert page.locator('[data-shot=cursors]').get_attribute('aria-pressed') == 'true'
        assert page.locator('#shortcut').inner_text() == 'Ctrl D'
        for shot in ('search', 'review', 'automation', 'cursors', 'palette', 'editor'):
            page.locator(f'[data-shot={shot}]').click()
            page.wait_for_function('s => {const im = document.querySelector("#shot"); return im.complete && im.naturalWidth > 0 && im.src.endsWith(s+".webp")}', arg=shot)
            assert page.locator('#full-shot').get_attribute('href').endswith(shot + '.webp')
        page.locator('.theme').click()
        assert 'light' in page.locator('html').get_attribute('class')
        seen = set()
        for platform in ('windows', 'linux', 'macos'):
            page.locator(f'[data-os={platform}]').click()
            assert page.locator(f'[data-os={platform}]').get_attribute("aria-pressed") == "true"
            platform_links = {href for href in expected if f"-{platform}-" in href}
            variants = {cpu for cpu in ("x86_64", "aarch64")
                        if any(f"-{platform}-{cpu}" in href for href in platform_links)}
            assert page.locator('#processors').is_visible() == (len(variants) > 1)
            if len(variants) > 1:
                for cpu in sorted(variants):
                    page.locator('#architecture').select_option(cpu)
                    filtered = {row.get_attribute("href") for row in page.locator('#assets .download').all()}
                    assert filtered == {href for href in platform_links if f'-{platform}-{cpu}' in href}
                    if width == 1440 and platform == 'windows':
                        assert page.locator('#suggest').get_attribute('href') in filtered
                page.locator('#architecture').select_option('all')
            for row in page.locator('#assets .asset').all():
                link = row.locator('a.download')
                href = link.get_attribute('href')
                assert href in expected and href not in seen
                item = expected[href]
                assert f"-{platform}-" in item["name"]
                assert item['digest'].removeprefix("sha256:") in row.inner_text()
                assert href.split('/download/')[1].split('/')[0] in row.inner_text()
                seen.add(href)
                if width == 1440 and item['name'].endswith("-windows-x86_64-setup.exe"):
                    assert page.locator('#suggest').get_attribute('href') == href
                    path = Path("dist/public") / item["name"]
                    if os.getenv("CHECK_DOWNLOAD"):
                        with page.expect_download(timeout=240000) as pending:
                            page.locator('#suggest').click(timeout=180000)
                        download = pending.value
                        assert download.suggested_filename == item["name"]
                        path = download.path()
                        with path.open("rb") as f:
                            assert "sha256:" + hashlib.file_digest(f, "sha256").hexdigest() == item["digest"]
                        print("Browser download matched the Windows installer checksum", flush=True)
                    if path.exists():
                        requests = []
                        def observe(request):
                            requests.append(request.url)
                        page.on('request', observe)
                        page.locator('#verify summary').click()
                        picker = page.locator('#package')
                        picker.set_input_files(path)
                        page.get_by_text("SHA-256 matches " + item["name"], exact=False).wait_for(timeout=10000)
                        with tempfile.TemporaryDirectory() as folder:
                            invalid = Path(folder) / "damaged.exe"
                            data = bytearray(path.read_bytes())
                            data[-1] ^= 1
                            invalid.write_bytes(data)
                            picker.set_input_files(invalid)
                            page.get_by_text("Checksum mismatch.", exact=False).wait_for(timeout=10000)
                            incomplete = Path(folder) / "partial.exe"
                            incomplete.write_bytes(data[:100])
                            picker.set_input_files(incomplete)
                            page.get_by_text("Size mismatch.", exact=False).wait_for(timeout=10000)
                        page.remove_listener('request', observe)
                        assert not requests, requests
                        print("On-device verification accepted the installer and rejected changed and truncated files without network requests", flush=True)
            assert page.evaluate('document.documentElement.scrollWidth') <= width
        assert seen == set(expected)
        page.locator('nav a[href="guide.html"]').click()
        page.wait_for_load_state('load')
        page.wait_for_selector('#install')
        page.wait_for_function("getComputedStyle(document.querySelector('main.guide')).maxWidth !== 'none'")
        assert 'Extension / Underscores' in page.locator('#extensions').inner_text()
        assert 'log_days = 0' in page.locator('#settings').inner_text()
        assert page.locator('#review h2').inner_text() == "Review a rename"
        assert page.evaluate("Array.from(document.querySelectorAll('pre')).every(e => e.scrollWidth <= e.clientWidth + 1)")
        assert page.url == urljoin(base, 'guide.html')
        assert page.evaluate('document.documentElement.scrollWidth') <= width
        assert not errors, errors
        print(f'{width}px: verified {len(seen)} package links and guide', flush=True)
        page.close()
    browser.close()
