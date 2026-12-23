import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const config = JSON.parse(
  readFileSync('src-tauri/tauri.conf.json', 'utf8'),
)
const { csp, devCsp } = config.app.security

test('production Tauri CSP is enabled and denies dangerous fallback sources', () => {
  assert.ok(csp && typeof csp === 'object')
  assert.equal(csp['default-src'], "'self' customprotocol: asset:")
  assert.equal(csp['object-src'], "'none'")
  assert.equal(csp['base-uri'], "'self'")
  assert.equal(csp['form-action'], "'self'")
  assert.equal(csp['frame-ancestors'], "'none'")
  assert.equal(csp['script-src'], "'self'")
  assert.doesNotMatch(csp['script-src'], /unsafe-inline|unsafe-eval|data:|blob:/)
})

test('production CSP permits only the required local application resources', () => {
  assert.equal(csp['connect-src'], 'ipc: http://ipc.localhost')
  assert.equal(csp['font-src'], "'self'")
  assert.equal(csp['img-src'], "'self' asset: http://asset.localhost")
  assert.equal(csp['style-src'], "'self'")
  assert.equal(csp['style-src-attr'], "'unsafe-inline'")
})

test('development CSP allows only the local Vite server in addition to Tauri IPC', () => {
  assert.ok(devCsp && typeof devCsp === 'object')
  assert.match(devCsp['connect-src'], /http:\/\/localhost:5173/)
  assert.match(devCsp['connect-src'], /ws:\/\/localhost:5173/)
  assert.doesNotMatch(devCsp['script-src'], /unsafe-inline|unsafe-eval|data:|blob:/)
})

test('production CSP does not allow remote origins or data/blob resources', () => {
  const serialized = Object.values(csp).join(' ')
  assert.doesNotMatch(serialized, /https:\/\//)
  assert.doesNotMatch(serialized, /data:|blob:/)
})
