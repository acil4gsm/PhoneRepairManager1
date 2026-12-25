import type { PageId } from './navigation'
import type { TranslationKey } from '../i18n'

/**
 * Canonical translation key for every navigable application page.
 * Keeping this map separate makes navigation coverage testable without
 * rendering React components.
 */
export const pageTitleTranslationKeys = {
  Dashboard: 'page.dashboard',
  'Repair Orders': 'page.repairOrders',
  Customers: 'page.customers',
  Devices: 'page.devices',
  Inventory: 'page.inventory',
  Suppliers: 'page.suppliers',
  Invoices: 'page.invoices',
  Expenses: 'page.expenses',
  Reports: 'page.reports',
  Settings: 'page.settings',
  Employees: 'page.employees',
  'Audit Log': 'page.auditLog',
} satisfies Record<PageId, TranslationKey>

export function getPageTitleTranslationKey(page: PageId): TranslationKey {
  return pageTitleTranslationKeys[page]
}
