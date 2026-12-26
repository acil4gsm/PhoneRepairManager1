import assert from 'node:assert/strict'

describe('Phone Repair Manager desktop smoke workflow', () => {
  it('bootstraps the owner, enforces login, and navigates the shop workspace', async () => {
    const username = 'e2e_super_admin'
    const displayName = 'E2E Super Admin'
    const password = 'PRM-E2E-Owner-2026!Secure'

    await browser.waitUntil(
      async () => {
        const state = await browser.execute(() => ({
          readyState: document.readyState,
          title: document.title,
          bodyText: document.body?.innerText?.slice(0, 4000) ?? '',
          rootPresent: Boolean(document.getElementById('root')),
          rootText: document.getElementById('root')?.innerText?.slice(0, 4000) ?? '',
        }))
        return state.readyState === 'complete' && (
          await $('input[autocomplete="username"]').isDisplayed().catch(() => false)
        ) || Boolean(state.bodyText.trim())
      },
      {
        timeout: 60000,
        interval: 1000,
        timeoutMsg: 'The desktop webview did not render application content',
      },
    )

    const initialState = await browser.execute(() => ({
      title: document.title,
      bodyText: document.body?.innerText?.slice(0, 4000) ?? '',
      rootText: document.getElementById('root')?.innerText?.slice(0, 4000) ?? '',
      rootHtml: document.getElementById('root')?.innerHTML?.slice(0, 2000) ?? '',
    }))
    console.log('PRM_E2E_INITIAL_VIEW', JSON.stringify(initialState))

    const usernameField = await $('input[autocomplete="username"]')
    const startupAlert = await $('[role="alert"]')
    if (!(await usernameField.isDisplayed().catch(() => false))) {
      const alertText = await startupAlert.getText().catch(() => '')
      assert.fail(
        alertText
          ? `Application startup displayed an error instead of the authentication form: ${alertText}`
          : `Authentication form was not rendered. Initial WebView state: ${JSON.stringify(initialState)}`,
      )
    }

    const languageSelector = await $('select[aria-label]')
    await languageSelector.selectByAttribute('value', 'en')

    await usernameField.setValue(username)
    await (await $('input[autocomplete="name"]')).setValue(displayName)

    const setupPasswords = await $$('input[autocomplete="new-password"]')
    assert.equal(setupPasswords.length, 2, 'first-run setup must request password confirmation')
    await setupPasswords[0].setValue(password)
    await setupPasswords[1].setValue(password)
    await (await $('button[type="submit"]')).click()

    const pageHeading = await $('header h2')
    await pageHeading.waitForDisplayed({ timeout: 60000 })
    await browser.waitUntil(async () => (await pageHeading.getText()) === 'Dashboard', {
      timeout: 60000,
      timeoutMsg: 'Super Admin bootstrap did not open the dashboard',
    })

    const navigation = await $$('aside nav button')
    const labels = await Promise.all(navigation.map(button => button.getText()))
    assert.ok(labels.some(label => label.includes('Audit Log')), 'Super Admin must see Audit Log')

    const pages = [
      'Repair Orders',
      'Customers',
      'Devices',
      'Inventory',
      'Suppliers',
      'Invoices',
      'Expenses',
      'Reports',
      'Employees',
      'Audit Log',
      'Settings',
      'Dashboard',
    ]

    for (const page of pages) {
      const item = await $(
        `//aside//nav//button[.//span[normalize-space()="${page}"]]`,
      )
      await item.waitForClickable({ timeout: 15000 })
      await item.click()
      await browser.waitUntil(async () => (await pageHeading.getText()) === page, {
        timeout: 20000,
        timeoutMsg: `Navigation did not open the "${page}" page`,
      })
    }

    const footerSignOut = await $('footer button:last-child')
    await footerSignOut.click()

    const loginPassword = await $('input[autocomplete="current-password"]')
    await loginPassword.waitForDisplayed({ timeout: 15000 })
    await (await $('input[autocomplete="username"]')).setValue(username)
    await loginPassword.setValue('Incorrect-Password-2026!')
    await (await $('button[type="submit"]')).click()

    const authError = await $('[role="alert"]')
    await authError.waitForDisplayed({ timeout: 15000 })
    assert.ok((await authError.getText()).length > 0, 'invalid login must show an error')

    await (await $('input[autocomplete="username"]')).setValue(username)
    await (await $('input[autocomplete="current-password"]')).setValue(password)
    await (await $('button[type="submit"]')).click()
    await pageHeading.waitForDisplayed({ timeout: 30000 })
    await browser.waitUntil(async () => (await pageHeading.getText()) === 'Dashboard', {
      timeout: 30000,
      timeoutMsg: 'valid Super Admin credentials did not restore the session',
    })
  })
})
