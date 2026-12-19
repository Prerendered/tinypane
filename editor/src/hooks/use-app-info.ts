// Loads the editor's own name and version once, for the window shell.

import { useEffect, useState } from 'react'

import { getAppInfo } from '@/lib/ipc'

import type { AppInfo } from '@/types/app-info'

type UseAppInfoResult = { appInfo: AppInfo | undefined; isLoading: boolean }

export function useAppInfo(): UseAppInfoResult {
  const [appInfo, setAppInfo] = useState<AppInfo>()
  const [isLoading, setIsLoading] = useState(true)

  useEffect(() => {
    let isCurrent = true
    getAppInfo().then((result) => {
      if (!isCurrent) return
      if (result.ok) setAppInfo(result.value)
      setIsLoading(false)
    })
    return () => {
      isCurrent = false
    }
  }, [])

  return { appInfo, isLoading }
}
