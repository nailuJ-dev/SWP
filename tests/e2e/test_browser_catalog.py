"""Run only with the built frontend and the configured public-demo Rust API."""
import os
from pathlib import Path
from playwright.sync_api import sync_playwright, expect

ROOT = Path(__file__).resolve().parents[2]
URL = os.environ.get('SWP_BROWSER_URL', 'http://127.0.0.1:4173')
TOKEN = os.environ['SWP_READ_TOKEN']

with sync_playwright() as pw:
    browser = pw.chromium.launch()
    page = browser.new_page()
    errors = []
    external = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    def filter_request(route):
        if route.request.url.startswith(URL + '/'):
            route.continue_()
        else:
            external.append(route.request.url)
            route.abort()
    page.route('**/*', filter_request)
    page.goto(URL, wait_until='networkidle')
    token = page.get_by_placeholder('Operator access token')
    load = page.get_by_role('button', name='Load research catalogue')
    expect(load).to_be_disabled()
    token.fill('invalid-token')
    load.click()
    expect(page.get_by_role('alert')).to_contain_text('HTTP 401')
    token.fill(TOKEN)
    load.click()
    expect(page.get_by_text('2 reviews', exact=False)).to_be_visible()
    expect(page.get_by_text('1 candidate(s)', exact=False)).to_be_visible()
    page.get_by_text('Evidence graph relations', exact=True).click()
    expect(page.get_by_text('evaluated_on', exact=False).first).to_be_visible()
    token.fill('')
    expect(load).to_be_disabled()
    expect(page.get_by_text('2 reviews', exact=False)).to_have_count(0)
    page.locator('input[type=file]').set_input_files(ROOT / 'docs/releases/v0.9.0-dev.5/public-demo/review.json')
    expect(page.get_by_text('Imported record (unverified)')).to_be_visible()
    assert not errors, errors
    assert not external, external
    browser.close()
print('Browser E2E PASS: built frontend, real auth/catalogue, token reset, evidence and local review, no external traffic')
