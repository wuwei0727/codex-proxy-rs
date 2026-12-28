import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
// eslint-disable-next-line test/no-import-node-test -- 前端使用 Node 内置测试运行器
import check from 'node:test'
import { getStaticTOMLValue, parseTOML } from 'toml-eslint-parser'
import { buildConfigCommand } from '../src/views/key-usage/utils/codexConfig.ts'

const key = 'demo\'$(echo bad) `echo bad` ‘密钥’ "\\'
const template = `model = "new"
[model_providers.OpenAI]
name = "OpenAI"
base_url = "http://127.0.0.1:1/v1"
experimental_bearer_token = ${JSON.stringify(key)}
supports_websockets = true
[model_providers.OpenAI.http_headers]
X-OpenAI-Actor-Authorization = "proxy-managed"
[features]
goals = true`

for (const platform of ['windows', 'macos']) {
  check(`${platform} 命令逐项写入，密钥中的引号和终端语法只作为数据`, () => {
    const command = buildConfigCommand(template, platform)
    assert.doesNotMatch(command, /[\r\n]/)
    const json = command.match(/'(\{"id":2,[^']+\})'/)?.[1]
    const request = JSON.parse(json)
    assert.equal(request.method, 'config/batchWrite')
    const values = Object.fromEntries(request.params.edits.map(edit => [edit.keyPath, edit.value]))
    assert.equal(values['model_providers.OpenAI.experimental_bearer_token'], key)
    assert.equal(values['model_providers.OpenAI.http_headers.X-OpenAI-Actor-Authorization'], 'proxy-managed')
    assert.equal(values['model_providers.OpenAI.supports_websockets'], true)
    assert.equal(values['features.goals'], true)
    assert.equal(values.features, undefined)
  })
}

const windows = process.platform === 'win32'
const cli = windows ? 'codex.exe' : 'codex'
const available = spawnSync(cli, ['--version']).status === 0
check('本机 Codex 执行命令时备份并合并配置，遇到损坏文件停止写入', { skip: !available }, (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'cpr-config-'))
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 3 }))
  const file = join(dir, 'config.toml')
  const original = 'model = "old" # note\n[features]\nimage_generation = true\n[mcp_servers.foo]\ncommand = "foo"\n'
  writeFileSync(file, original)
  const command = buildConfigCommand(template, windows ? 'windows' : 'macos')
  function run() {
    return spawnSync(windows ? 'powershell.exe' : '/bin/sh', windows
      ? [
          '-NoProfile',
          '-NonInteractive',
          '-Command',
          command,
        ]
      : ['-c', command], {
      env: { ...process.env, CODEX_HOME: dir },
      cwd: dir,
      timeout: 40000,
    })
  }
  assert.equal(run().status, 0)
  const result = readFileSync(file, 'utf8')
  const config = getStaticTOMLValue(parseTOML(result))
  assert.equal(config.model, 'new')
  assert.equal(config.features.image_generation, true)
  assert.equal(config.features.goals, true)
  assert.equal(config.mcp_servers.foo.command, 'foo')
  assert.equal(config.model_providers.OpenAI.experimental_bearer_token, key)
  assert.match(result, /# note/)
  const backup = readdirSync(dir).find(name => name.startsWith('config.toml.bak.'))
  assert.equal(readFileSync(join(dir, backup), 'utf8'), original)
  writeFileSync(file, '[bad')
  assert.notEqual(run().status, 0)
  assert.equal(readFileSync(file, 'utf8'), '[bad')
})
