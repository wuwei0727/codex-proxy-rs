import assert from 'node:assert/strict'
// eslint-disable-next-line test/no-import-node-test -- 前端使用 Node 内置测试运行器
import check from 'node:test'
import { mergeCodexConfig, replaceConfig } from '../src/views/key-usage/utils/codexConfig.ts'

const template = `model = "new"
[model_providers.OpenAI]
experimental_bearer_token = "test"
[model_providers.OpenAI.capabilities]
remote_compaction = "v2"
[features]
goals = true
image_generation = true`

check('增量更新保留其他表、注释、换行和同名字段，重复更新不改变结果', () => {
  const original = '\uFEFFmodel = "old" # note\r\n[model_providers."OpenAI"] # custom\r\nextra = 1\r\n[features]\r\ngoals=false # flag\r\ncustom=true\r\n[mcp_servers.foo]\r\nmodel="local"'
  const result = mergeCodexConfig(original, template)
  assert.ok(result.startsWith('\uFEFFmodel = "new" # note\r\n'))
  assert.ok(result.includes('[model_providers."OpenAI"] # custom\r\nexperimental_bearer_token = "test"\r\nextra = 1'))
  assert.ok(result.includes('goals=true # flag\r\ncustom=true\r\n[mcp_servers.foo]\r\nmodel="local"'))
  assert.ok(result.includes('[model_providers.OpenAI.capabilities]\r\nremote_compaction = "v2"'))
  assert.equal(mergeCodexConfig(result, template), result)
})

check('空文件、末尾空表和含多行字符串的文件可以安全更新', () => {
  for (const text of ['', '[features]', 'note = """\n[features]\ngoals=false\n"""']) {
    const result = mergeCodexConfig(text, template)
    assert.ok(result.includes('image_generation = true'))
    assert.equal(mergeCodexConfig(result, template), result)
  }
})

check('语法错误和冲突表不会被覆盖', () => {
  for (const text of [
    '[foo',
    'model=1\nmodel=2',
    'features = { other = true }',
    'model = { custom = 1 }',
  ])
    assert.throws(() => mergeCodexConfig(text, template))
})

check('保存和撤销都要检测期间发生的外部修改', async () => {
  let value = 'old'
  let aborted = false
  const handle = {
    getFile: async () => new Blob([value]),
    async createWritable() {
      let pending
      return {
        async write(text) { pending = text },
        async close() { value = pending },
        async abort() { aborted = true },
      }
    },
  }
  await replaceConfig(handle, 'old', 'new')
  assert.equal(value, 'new')
  value = 'external'
  await assert.rejects(replaceConfig(handle, 'new', 'old'))
  assert.equal(value, 'external')
  assert.ok(aborted)
})
