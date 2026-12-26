import assert from 'node:assert/strict'

describe('Phone Repair Manager desktop smoke workflow', () => {
  it('bootstraps the owner, enforces login, and navigates the shop workspace', async () => {
    const username = 'e2e_super_admin'
    const displayName = 'E2E Super Admin'
    const password = 'e2e-test-passphrase-2026'

    const usernameField = await $('input[autocomplete="username"]')
    const startupAlert = await $('[role="alert"]')
    const startupRendered = await browser
      .waitUntil(
        async () =>
          (await usernameField.isDisplayed().catch(() => false)) ||
          (await startupAlert.isDisplayed().catch(() => false)),
        {
          timeout: 60000,
          interval: 1000,
          timeoutMsg: 'Authentication form or startup alert did not appear',
        },
      )
      .then(() => true)
      .catch(() => false)

    if (!startupRendered) {
      const pageTitle = await browser.getTitle().catch(() => '<title unavailable>')
      const bodyText = await $('body').getText().catch(() => '<body text unavailable>')
      assert.fail(
        `Desktop startup rendered neither authentication nor an alert. Page title: ${pageTitle}. Visible text: ${bodyText.slice(0, 4000)}`,
      )
    }

    if (!(await usernameField.isDisplayed().catch(() => false))) {
      const alertText = await startupAlert.getText().catch(() => '')
      const bodyText = await $('body').getText().catch(() => '')
      assert.fail(
        alertText
          ? `Application startup displayed an error instead of the authentication form: ${alertText}`
          : `Authentication form was not rendered. Visible WebView text: ${bodyText.slice(0, 4000)}`,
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

    const navigation = await $$( 'aside nav button' )
    const labels = []
    for (let index = 0; index < navigation.length; index += 1) {
      const text = await navigation[index].getText()
      const title = await navigation[index].getAttribute('title')
      labels.push(text || title || '')
    }
    assert.ok(labels.some(label => label.includes('Audit Log')), 'Super Admin must see Audit Log')

    // Use the labels rendered by the application as the source of truth.
    // This keeps the smoke test aligned with the actual navigation wording.
    const pages = [...new Set(labels.map(label => label.trim()).filter(Boolean))]

    for (const page of pages) {
      const items = await $$('aside nav button')
      let target
      for (const item of items) {
        const text = await item.getText().catch(() => '')
        const title = await item.getAttribute('title').catch(() => '')
        if (text.trim() === page || title?.trim() === page) {
          target = item
          break
        }
      }
      assert.ok(target, `Navigation item "${page}" must exist`)
      // The sidebar has its own overflow container; scroll that container
      // directly so WebDriver sees the navigation button inside the viewport.
      await browser.execute(element => {
        let ancestor = element.parentElement
        while (ancestor) {
          const overflowY = window.getComputedStyle(ancestor).overflowY
          if (
            (overflowY === 'auto' || overflowY === 'scroll') &&
            ancestor.scrollHeight > ancestor.clientHeight
          ) {
            const elementRect = element.getBoundingClientRect()
            const containerRect = ancestor.getBoundingClientRect()
            if (elementRect.bottom > containerRect.bottom) {
              ancestor.scrollTop += elementRect.bottom - containerRect.bottom
            } else if (elementRect.top < containerRect.top) {
              ancestor.scrollTop -= containerRect.top - elementRect.top
            }
            return
          }
          ancestor = ancestor.parentElement
        }
        element.scrollIntoView({ block: 'nearest' })
      }, target)
      await target.waitForDisplayed({ timeout: 10000 })
      await target.click()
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
