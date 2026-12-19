// Fails when an installed package's licence is not on the list that can ship inside an MIT project.

import { readdir } from 'node:fs/promises'
import { join } from 'node:path'

// Permissive licences only; anything else needs a recorded decision before it is added here.
const ALLOWED_LICENSES = new Set([
  '0BSD',
  'Apache-2.0',
  'BSD-2-Clause',
  'BSD-3-Clause',
  'BlueOak-1.0.0',
  'CC0-1.0',
  'ISC',
  'MIT',
  'MIT-0',
  'MPL-2.0',
  'Unlicense',
])

const NODE_MODULES_FOLDER = join(import.meta.dir, '..', 'node_modules')

type PackageLicense = { name: string; license: string }

async function listPackageFolders(folder: string): Promise<string[]> {
  const entries = await readdir(folder, { withFileTypes: true })
  const folders: string[] = []
  for (const entry of entries) {
    if (entry.name.startsWith('.')) continue
    const path = join(folder, entry.name)
    if (entry.name.startsWith('@')) folders.push(...(await listPackageFolders(path)))
    else folders.push(path)
  }
  return folders
}

async function getPackageLicense(folder: string): Promise<PackageLicense | undefined> {
  const manifest = Bun.file(join(folder, 'package.json'))
  if (!(await manifest.exists())) return undefined
  const { name, license } = await manifest.json()
  return { name: String(name), license: typeof license === 'string' ? license : 'UNKNOWN' }
}

/** An SPDX `A OR B` expression passes when any alternative is allowed; `A AND B` needs every part. */
function isAllowed(license: string): boolean {
  const expression = license.replace(/[()]/g, '')
  return expression
    .split(' OR ')
    .some((alternative) => alternative.split(' AND ').every((part) => ALLOWED_LICENSES.has(part)))
}

const folders = await listPackageFolders(NODE_MODULES_FOLDER)
const packages = (await Promise.all(folders.map(getPackageLicense))).filter(
  (entry) => entry !== undefined,
)
const rejected = packages.filter((entry) => !isAllowed(entry.license))

for (const entry of rejected) {
  process.stderr.write(`licence not allowed: ${entry.name} (${entry.license})\n`)
}
process.stdout.write(`${packages.length} packages checked, ${rejected.length} rejected\n`)
process.exit(rejected.length === 0 ? 0 : 1)
