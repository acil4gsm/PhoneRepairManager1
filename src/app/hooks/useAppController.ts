import { useState } from 'react'

import type { PageId } from '../config/navigation'
import { useAppearance } from './useAppearance'
import { useLocalization } from './useLocalization'

export function useAppController() {
  const [activePage, setActivePage] = useState<PageId>('Dashboard')
  const [search, setSearch] = useState('')
  const [sidebarOpen, setSidebarOpen] = useState(false)
  const [collapsed, setCollapsed] = useState(false)

  const appearance = useAppearance()
  const localization = useLocalization()

  function navigate(page: PageId) {
    setActivePage(page)
    setSidebarOpen(false)
  }

  function openSidebar() {
    setSidebarOpen(true)
  }

  function closeSidebar() {
    setSidebarOpen(false)
  }

  function toggleSidebarCollapsed() {
    setCollapsed(current => !current)
  }

  return {
    activePage,
    search,
    sidebarOpen,
    collapsed,

    navigate,
    setSearch,
    openSidebar,
    closeSidebar,
    toggleSidebarCollapsed,

    ...appearance,
    ...localization,
  }
}
