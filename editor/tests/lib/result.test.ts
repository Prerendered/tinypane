// Guards the Result helpers every fallible editor function is built on.

import { describe, expect, it } from 'bun:test'

import { err, ok } from '@/lib/result'

describe('ok', () => {
  it('wraps a value as a success', () => {
    expect(ok(3)).toEqual({ ok: true, value: 3 })
  })
})

describe('err', () => {
  it('wraps an error as a failure', () => {
    const error = { code: 'unknown', message: 'nope' }

    expect(err(error)).toEqual({ ok: false, error })
  })
})
