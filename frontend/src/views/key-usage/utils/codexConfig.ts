import type { AST } from 'toml-eslint-parser'
import { parseTOML } from 'toml-eslint-parser'

function indexConfig(text: string) {
  const tables = new Map<string, number>([
    ['[]', 0],
  ])
  const fields = new Map<string, AST.TOMLKeyValue>()
  const entries: { path: (string | number)[], field: AST.TOMLKeyValue }[] = []

  function add(parent: (string | number)[], field: AST.TOMLKeyValue) {
    const path = [
      ...parent,
      ...field.key.keys.map(key => key.type === 'TOMLBare'
        ? key.name
        : key.value),
    ]
    fields.set(JSON.stringify(path), field)
    entries.push({ path, field })
  }

  for (const node of parseTOML(text, { tomlVersion: '1.0' }).body[0].body) {
    if (node.type === 'TOMLKeyValue') {
      add([], node)
      continue
    }
    const end = text.indexOf('\n', node.key.range[1])
    tables.set(JSON.stringify(node.resolvedKey), end < 0
      ? text.length
      : end + 1)
    for (const field of node.body)
      add(node.resolvedKey, field)
  }
  return { tables, fields, entries }
}

// 只替换模板命中的值，保留原文中的注释、换行、缩进和其他表。
export function mergeCodexConfig(original: string, template: string) {
  const bom = original.startsWith('\uFEFF')
    ? '\uFEFF'
    : ''
  const text = original.slice(bom.length)
  const eol = text.includes('\r\n')
    ? '\r\n'
    : '\n'
  const current = indexConfig(text)
  const target = indexConfig(template)
  const edits: { start: number, end: number, value: string }[] = []
  const additions = new Map<string, string[]>()
  for (const { field, path } of target.entries) {
    const existing = current.fields.get(JSON.stringify(path))
    if (existing) {
      if (existing.value.type !== 'TOMLValue')
        throw new Error('Unexpected compound value')
      const [start, end] = existing.value.range
      edits.push({
        start,
        end,
        value: template.slice(...field.value.range),
      })
      continue
    }
    const table = JSON.stringify(path.slice(0, -1))
    const lines = additions.get(table) ?? []
    if (!lines.length && !current.tables.has(table))
      lines.push('', `[${path.slice(0, -1).join('.')}]`)
    lines.push(template.slice(...field.range))
    additions.set(table, lines)
  }

  let tail = ''
  for (const [table, lines] of additions) {
    const start = current.tables.get(table)
    const value = lines.join(eol) + eol
    if (start === undefined) {
      tail += value
    }
    else {
      edits.push({ start, end: start, value: (start && text[start - 1] !== '\n'
        ? eol
        : '') + value })
    }
  }
  let result = text
  for (const { start, end, value } of edits.sort((a, b) => b.start - a.start))
    result = result.slice(0, start) + value + result.slice(end)
  result += tail

  // 表与内联表冲突、重复定义等情况必须在打开写入流前失败。
  const merged = indexConfig(result)
  for (const [key, field] of target.fields) {
    const actual = merged.fields.get(key)
    if (!actual || result.slice(...actual.value.range) !== template.slice(...field.value.range))
      throw new Error('Config mismatch')
  }
  return bom + result
}

export async function readConfig(handle: FileSystemFileHandle) {
  const file = await handle.getFile()
  return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(await file.arrayBuffer())
}

export async function replaceConfig(handle: FileSystemFileHandle, before: string, after: string) {
  const stream = await handle.createWritable()
  try {
    await stream.write(after)
    if (await readConfig(handle) !== before)
      throw new Error('File changed')
    await stream.close()
  }
  catch (error) {
    await stream.abort().catch(() => {})
    throw error
  }
  if (await readConfig(handle) !== after)
    throw new Error('Verification failed')
}
