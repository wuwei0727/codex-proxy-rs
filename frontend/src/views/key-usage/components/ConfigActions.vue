<script setup lang="ts">
import { ZButton } from '@codex-proxy/ui'
import { get, set } from 'idb-keyval'
import { onScopeDispose, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { notification } from '@/plugins/notification'
import { mergeCodexConfig, readConfig, replaceConfig } from '../utils/codexConfig'

const props = defineProps<{ codex: boolean, text: string }>()
defineEmits<{ copy: [text: string] }>()
const { t } = useI18n({ useScope: 'global' })
const picker = window as Window & { showOpenFilePicker?: () => Promise<FileSystemFileHandle[]> }
const storageKey = 'cpr-codex-config-file'
const handle = shallowRef<FileSystemFileHandle>()
const undo = shallowRef<{ file: FileSystemFileHandle, before: string, after: string }>()
const busy = shallowRef(false)
let disposed = false
onScopeDispose(() => {
  disposed = true
})

// 只持久化用户授权的文件句柄，原文和密钥随弹窗销毁。
if (props.codex && picker.showOpenFilePicker) {
  get<FileSystemFileHandle>(storageKey).then((saved) => {
    if (!busy.value && !handle.value)
      handle.value = saved
  }).catch(() => {})
}

async function update(action: 'apply' | 'select' | 'undo') {
  if (busy.value || !picker.showOpenFilePicker)
    return
  busy.value = true
  const template = props.text
  try {
    if (action === 'undo' && undo.value) {
      const { file, before, after } = undo.value
      await replaceConfig(file, after, before)
      undo.value = undefined
      notification.success({
        message: t('keys.configuration.restored'),
      })
      return
    }
    const file = action === 'apply' && handle.value
      ? handle.value
      : (await picker.showOpenFilePicker())[0]
    if (!file || file.name !== 'config.toml') {
      notification.error({
        message: t('keys.configuration.wrongFile'),
      })
      return
    }
    if ('requestPermission' in file && typeof file.requestPermission === 'function'
      && await file.requestPermission({ mode: 'readwrite' }) !== 'granted') {
      throw new Error('Permission denied')
    }
    const before = await readConfig(file)
    let after: string
    try {
      after = mergeCodexConfig(before, template)
    }
    catch {
      notification.error({
        message: t('keys.configuration.invalidToml'),
      })
      return
    }
    if (disposed || props.text !== template)
      return
    if (before !== after) {
      await replaceConfig(file, before, after)
      undo.value = { file, before, after }
    }
    handle.value = file
    void set(storageKey, file).catch(() => {})
    notification.success({
      message: before === after
        ? t('keys.configuration.unchanged')
        : t('keys.configuration.updated'),
    })
  }
  catch (error) {
    if (!(error instanceof DOMException && error.name === 'AbortError')) {
      notification.error({
        message: t('keys.configuration.fileError'),
      })
    }
  }
  finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="flex w-full flex-col gap-2">
    <p v-if="codex" class="m-0 text-left text-z-sm text-z-text-secondary">
      {{ picker.showOpenFilePicker ? t('keys.configuration.fileHint') : t('keys.configuration.unsupported') }}
    </p>
    <div class="flex flex-wrap justify-end gap-2">
      <ZButton v-if="undo" :disabled="busy" @click="update('undo')">
        {{ t('keys.configuration.undoUpdate') }}
      </ZButton>
      <ZButton v-if="handle" :disabled="busy" @click="update('select')">
        {{ t('keys.configuration.chooseFile') }}
      </ZButton>
      <ZButton @click="$emit('copy', text)">
        {{ t('keys.configuration.copyConfig') }}
      </ZButton>
      <ZButton v-if="codex && picker.showOpenFilePicker" type="primary" :loading="busy" @click="update('apply')">
        {{ t('keys.configuration.updateFile') }}
      </ZButton>
    </div>
  </div>
</template>
