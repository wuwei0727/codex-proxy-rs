<script setup lang="ts">
import type { CommandPlatform } from '../utils/codexConfig'
import { ZButton, ZSegmented } from '@codex-proxy/ui'
import { Terminal } from '@lucide/vue'
import { shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { buildConfigCommand } from '../utils/codexConfig'

defineProps<{ codex: boolean, text: string }>()
defineEmits<{ copy: [text: string] }>()
const { t } = useI18n({ useScope: 'global' })
const platform = shallowRef<CommandPlatform>(/Mac/i.test(navigator.platform)
  ? 'macos'
  : 'windows')
const platforms = [
  { label: 'Windows', value: 'windows' },
  { label: 'macOS', value: 'macos' },
]
</script>

<template>
  <div class="flex w-full flex-col gap-2">
    <p v-if="codex" class="m-0 text-left text-z-sm text-z-text-secondary">
      {{ t('keys.configuration.commandHint', { shell: platform === 'windows' ? 'PowerShell' : 'Terminal' }) }}
    </p>
    <div class="flex flex-wrap items-center justify-end gap-2">
      <ZSegmented v-if="codex" v-model="platform" class="mr-auto" :options="platforms" :aria-label="t('keys.configuration.system')" />
      <div class="flex flex-wrap justify-end gap-2">
        <ZButton @click="$emit('copy', text)">
          {{ t('keys.configuration.copyConfig') }}
        </ZButton>
        <ZButton v-if="codex" type="primary" @click="$emit('copy', buildConfigCommand(text, platform))">
          <Terminal class="size-4" /> {{ t('keys.configuration.copyCommand') }}
        </ZButton>
      </div>
    </div>
  </div>
</template>
