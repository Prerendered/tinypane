// The Result type every fallible editor function returns, so errors are values and never thrown.

import type { AppError } from '@/types/app-error'

export type Result<T, E = AppError> = { ok: true; value: T } | { ok: false; error: E }

export function ok<T>(value: T): Result<T, never> {
  return { ok: true, value }
}

export function err<E = AppError>(error: E): Result<never, E> {
  return { ok: false, error }
}
