// The only file that calls Tauri's invoke(): every call into the editor's Rust side is typed here.

import { invoke } from '@tauri-apps/api/core'

import { IPC_COMMANDS, type IpcCommand, UNKNOWN_ERROR_CODE } from '@/constants/ipc'
import { err, ok, type Result } from '@/lib/result'

import type { AppError } from '@/types/app-error'
import type { AppInfo } from '@/types/app-info'

/** Turns whatever a rejected command carries into an AppError; a shape the Rust side never sends becomes `unknown`. */
export function parseAppError(cause: unknown): AppError {
  if (typeof cause === 'object' && cause !== null && 'code' in cause && 'message' in cause) {
    const { code, message } = cause
    if (typeof code === 'string' && typeof message === 'string') return { code, message }
  }
  return { code: UNKNOWN_ERROR_CODE, message: String(cause) }
}

async function invokeCommand<T>(
  command: IpcCommand,
  args?: Record<string, unknown>,
): Promise<Result<T>> {
  // The one place a rejection is caught: invoke() rejects with the command's serialised error.
  try {
    return ok(await invoke<T>(command, args))
  } catch (cause) {
    return err(parseAppError(cause))
  }
}

export function getAppInfo(): Promise<Result<AppInfo>> {
  return invokeCommand<AppInfo>(IPC_COMMANDS.getAppInfo)
}
