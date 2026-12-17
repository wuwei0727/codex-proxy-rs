import { useStorage } from '@vueuse/core'
import { computed, inject, provide } from 'vue'

export type AccountDisplayMode = 'masked' | 'full'

const adminDisplayMode = useStorage<AccountDisplayMode>(
  'codex-proxy:usage-account-display-mode',
  'full',
)

const keyUsageMode = Symbol('keyUsageMode')

export function provideKeyUsageDisplayMode() {
  provide(keyUsageMode, useStorage<AccountDisplayMode>('codex-proxy:key-usage-display-mode', 'masked'))
}

export function useAccountDisplayMode() {
  const accountDisplayMode = inject(keyUsageMode, adminDisplayMode)
  const isMasked = computed(() => accountDisplayMode.value === 'masked')
  const isFull = computed(() => accountDisplayMode.value === 'full')

  function toggle() {
    accountDisplayMode.value = accountDisplayMode.value === 'masked'
      ? 'full'
      : 'masked'
  }

  function setMode(mode: AccountDisplayMode) {
    accountDisplayMode.value = mode
  }

  return {
    accountDisplayMode,
    isMasked,
    isFull,
    toggle,
    setMode,
  }
}
