"""On a freshly restarted disposable daemon with a real interrupted write."""
import sys, secrets
from playwright.sync_api import sync_playwright
with sync_playwright() as pw:
    browser=pw.chromium.launch(channel='chrome')
    page=browser.new_page()
    errors=[]
    page.on('pageerror',lambda e:errors.append(str(e)))
    page.goto('http://127.0.0.1:'+str(int(sys.argv[1])))
    password=secrets.token_urlsafe()
    for k in ('#password','#confirmPassword'):page.fill(k,password)
    page.click('#auth button')
    page.wait_for_selector('#recovery')
    page.wait_for_function("document.querySelector('#paramStats').textContent.length>0")
    assert sys.argv[2] in page.text_content('#paramStats')
    page.click('#retryUpload')
    page.wait_for_selector('#review')
    assert 'RTL_LOIT_TIME' in page.inner_text('#delta')
    page.click('#decline')
    page.click('#undoUpload')
    page.wait_for_selector('#review')
    assert 'RTL_ALT' in page.inner_text('#delta')
    page.click('#approve')
    page.wait_for_selector('#recovery',state='hidden')
    page.wait_for_selector('#output:visible')
    assert 'Previous values verified' in page.inner_text('#output')
    assert not errors,errors
    print('PASS browser retry review, cancel and undo',sys.argv[2])
    browser.close()
