import { describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

// Guards the design floor: every colour-role pair stays above its contrast ratio
// in both themes, so a token edit that breaks the floor fails here, not in review.

const css = readFileSync(fileURLToPath(new URL('../src/app.css', import.meta.url)), 'utf8')

function readRoles(selector: string): Map<string, string> {
  const start = css.indexOf(`${selector} {`)
  const end = css.indexOf('}', start)
  const roles = new Map<string, string>()
  for (const match of css.slice(start, end).matchAll(/--([a-z-]+):\s*(#[0-9a-f]{6});/g)) {
    const [, name, value] = match
    if (name && value) roles.set(name, value)
  }
  return roles
}

function channel(value: number): number {
  const v = value / 255
  return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
}

function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16))
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)]
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}

// [foreground role, background role, minimum ratio]
const PAIRS: [string, string, number][] = [
  ['foreground', 'background', 4.5],
  ['foreground', 'surface', 4.5],
  ['foreground', 'surface-raised', 4.5],
  ['muted', 'background', 4.5],
  ['muted', 'surface', 4.5],
  ['muted', 'surface-raised', 4.5],
  ['primary', 'background', 4.5],
  ['primary', 'surface', 4.5],
  ['primary', 'surface-raised', 4.5],
  ['primary-foreground', 'primary', 4.5],
  ['destructive', 'background', 4.5],
  ['destructive', 'surface', 4.5],
  ['destructive', 'surface-raised', 4.5],
  ['destructive-foreground', 'destructive', 4.5],
  ['warning', 'background', 4.5],
  ['warning', 'surface', 4.5],
  ['warning', 'surface-raised', 4.5],
  ['warning-foreground', 'warning', 4.5],
  ['border-strong', 'background', 3],
  ['border-strong', 'surface', 3],
  ['border-strong', 'surface-raised', 3],
  ['ring', 'background', 3],
  ['ring', 'surface', 3],
  ['ring', 'surface-raised', 3],
]

describe('app.css colour roles', () => {
  for (const [theme, selector] of [
    ['dark', ':root'],
    ['light', ':root[data-theme="light"]'],
  ] as const) {
    const roles = readRoles(selector)
    test(`${theme} theme defines every role`, () => {
      for (const [fg, bg] of PAIRS) {
        expect(roles.has(fg)).toBe(true)
        expect(roles.has(bg)).toBe(true)
      }
    })
    for (const [fg, bg, min] of PAIRS) {
      test(`${theme}: ${fg} on ${bg} is at least ${min}:1`, () => {
        const ratio = contrast(roles.get(fg) ?? '#000000', roles.get(bg) ?? '#000000')
        expect(ratio).toBeGreaterThanOrEqual(min)
      })
    }
  }
})
