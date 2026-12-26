import path from 'node:path'
import { fileURLToPath } from 'node:url'

const directory = path.dirname(fileURLToPath(import.meta.url))
const application = path.resolve(directory, '../src-tauri/target/release/app.exe')

export const config = {
  runner: 'local',
  specs: [path.join(directory, 'specs/**/*.spec.mjs')],
  maxInstances: 1,
  maxInstancesPerCapability: 1,
  capabilities: [
    {
      browserName: 'tauri',
      'tauri:options': {
        application,
      },
    },
  ],
  services: [
    [
      '@wdio/tauri-service',
      {
        appBinaryPath: application,
        driverProvider: 'external',
        autoInstallTauriDriver: true,
        autoDownloadEdgeDriver: true,
        startTimeout: 60000,
        commandTimeout: 30000,
      },
    ],
  ],
  framework: 'mocha',
  mochaOpts: {
    ui: 'bdd',
    timeout: 180000,
  },
  reporters: ['spec'],
  logLevel: 'info',
  waitforTimeout: 15000,
  connectionRetryTimeout: 90000,
  connectionRetryCount: 2,
  bail: 1,
}
