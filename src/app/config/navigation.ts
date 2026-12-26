import {
  LayoutDashboard,
  Smartphone,
  Users,
  UserCog,
  ClipboardList,
  Package,
  Truck,
  Receipt,
  Wallet,
  BarChart3,
  Settings,
  ClipboardClock,
} from 'lucide-react'

import type { LucideIcon } from 'lucide-react'

export type PageId =
  | 'Dashboard'
  | 'Repair Orders'
  | 'Customers'
  | 'Devices'
  | 'Inventory'
  | 'Suppliers'
  | 'Invoices'
  | 'Expenses'
  | 'Reports'
  | 'Settings'
  | 'Employees'
  | 'Audit Log'

export interface NavigationItem {
  name: PageId
  icon: LucideIcon
  group: string
}

export const navigation: NavigationItem[] = [
  { name: 'Dashboard', icon: LayoutDashboard, group: 'Overview' },
  { name: 'Repair Orders', icon: ClipboardList, group: 'Operations' },
  { name: 'Customers', icon: Users, group: 'Operations' },
  { name: 'Devices', icon: Smartphone, group: 'Operations' },
  { name: 'Inventory', icon: Package, group: 'Management' },
  { name: 'Suppliers', icon: Truck, group: 'Management' },
  { name: 'Invoices', icon: Receipt, group: 'Finance' },
  { name: 'Expenses', icon: Wallet, group: 'Finance' },
  { name: 'Reports', icon: BarChart3, group: 'Finance' },
  { name: 'Employees', icon: UserCog, group: 'System' },
  { name: 'Audit Log', icon: ClipboardClock, group: 'System' },
  { name: 'Settings', icon: Settings, group: 'System' },
]
