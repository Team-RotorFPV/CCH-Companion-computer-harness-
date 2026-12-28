"""Real dashboard on an empty disposable service. Stub only Pi inventory and host operations."""
from playwright.sync_api import sync_playwright
import secrets

with sync_playwright() as pw:
    browser=pw.chromium.launch(channel='chrome')
    page=browser.new_page()
    page.set_default_timeout(5500)
    errors=[]
    page.on('pageerror',lambda e:errors.append(str(e)))
    info=dict(devices='eth0:ethernet:connected\nwlan0:wifi:disconnected',allowed=dict(interfaces=['eth0','wlan0'],flight=['eth0'],uart=True),saved=dict(home=dict(mode='wifi'),rescue=dict(mode='hotspot')))
    actions=[]
    def companion(route):
        v=route.request.post_data_json
        if v['op']=='inventory':
            return route.fulfill(json=dict(board='Raspberry Pi 5 Model B',architecture='arm64',interfaces=['eth0','wlan0'],addresses='',serial=['/dev/ttyAMA2','/dev/ttyACM0'],apps={},presets=[],sitl=False))
        if v['op']!='host': return route.continue_()
        data=v['data']
        op=data['action']
        actions.append(op)
        if op=='status':return route.fulfill(json=info)
        if op.startswith('uart'):
            return route.fulfill(json=dict(model='Pi 5',device='/dev/ttyAMA2',tx_gpio=4,rx_gpio=5,tx_pin=7,rx_pin=29,console=[],conflicts=[],owners=[],reboot_required=op=='uart-apply'))
        if op=='stage':
            assert data['dev']=='eth0' and data.get('flight') and data['address']=='192.168.144.2/24',data
            info['pending']=dict(name=data['name'],confirm_within_seconds=90)
            return route.fulfill(json=info['pending'])
        if op=='confirm':info['saved'][info['pending']['name']]=dict(mode='static',flight=True)
        if op in ['cancel','confirm']:info['pending']=None
        if op=='recovery':assert data['order']==['home','rescue']
        route.fulfill(json={})
    page.route('**/api',companion)
    page.goto('http://127.0.0.1:18739')
    secret=secrets.token_urlsafe()
    for field in ['#password','#confirmPassword']:page.fill(field,secret)
    click=page.click
    click('#auth button')
    click('#empty button')
    page.fill('[name=profile]','Network')
    page.fill('[name=drone]','Quad')
    click('#next')
    page.select_option('#connections select','udp')
    page.get_by_text('Set up Ethernet',exact=True).click()
    click('#net summary')
    click('#addStatic')
    click('#staticRoutes button')
    click('#addDns')
    click('#dnsRows button')
    for op in ['cancel','confirm']:
        if op=='confirm':page.check('[name=flight]')
        click('#net .primary')
        click('#askOK')
        click('[data-host='+op+']')
        page.wait_for_selector('#pendingActions',state='hidden')
    click('#closeHost')
    assert page.input_value('#network')=='fc-Quad'
    page.select_option('#connections select','uart')
    page.get_by_text('Set up GPIO serial',exact=True).click()
    click('[data-host=uart-plan]')
    click('[data-host=uart-apply]')
    click('#askOK')
    page.wait_for_function("document.querySelector('#hostResult').innerText.includes('Restart')")
    click('[data-host=status]')
    page.get_by_text('Automatic Wi-Fi recovery',exact=True).click()
    click('#addWifi')
    click('#addWifi')
    click('#order .remove')
    page.select_option('#hotspot','rescue')
    click('[data-host=recovery]')
    click('#closeHost')
    click('#cancel')
    assert {'stage','confirm','cancel','uart-plan','uart-apply','recovery'}<=set(actions)
    assert not errors,errors
    print('PASS network stage, rollback, confirm and reuse, UART, Wi-Fi, DNS and route controls (mock Pi)')
    browser.close()
