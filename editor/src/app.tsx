// The editor's root: composes features into the window and holds no logic of its own.

import type { JSX } from 'react'

import { useAppInfo } from '@/hooks/use-app-info'

export function App(): JSX.Element {
  const { appInfo } = useAppInfo()

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-2 bg-neutral-950 text-neutral-100">
      <h1 className="text-2xl font-semibold">{appInfo?.name ?? 'TinyPane'}</h1>
      {appInfo ? <p className="text-sm text-neutral-400">{appInfo.version}</p> : null}
    </main>
  )
}
