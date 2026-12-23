<script setup lang="ts">
import { ZButton } from '@codex-proxy/ui'
import { RefreshCw } from '@lucide/vue'
import { useEventListener } from '@vueuse/core'
import { shallowRef, useTemplateRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useFrontendUpdate } from '@/composables/useFrontendUpdate'
import { useAuthStore } from '@/stores/modules/auth'

const { t } = useI18n({ useScope: 'global' })
const { required, stale, refresh } = useFrontendUpdate()
const dialog = useTemplateRef<HTMLDialogElement>('dialog')
const auth = useAuthStore()
const edited = new WeakSet<Element>()
const drafts = shallowRef<string[]>([])

function showUpdate() {
  if (required.value && dialog.value?.isConnected && !dialog.value.open)
    dialog.value.showModal()
}

useEventListener(document, 'input', ({ target }) => {
  if (!(target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && target.type === 'text')))
    return
  if (auth.isAuthenticated && !target.closest('.z-input')?.querySelector('.z-input__password-toggle'))
    edited.add(target)
})

watch(required, (value) => {
  if (!value)
    return
  // 仅保留当前可见、手动编辑过的普通文本供复制，不读取密码、隐藏字段或登录凭据
  const fields = document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input[type="text"], textarea')
  drafts.value = Array.from(fields)
    .filter(field => edited.has(field) && !field.readOnly && field.getClientRects().length && !field.closest('[inert]'))
    .map(field => field.value)
    .filter(Boolean)
  // 原生模态层同时锁定已传送到 body 的弹窗和菜单
  showUpdate()
})
</script>

<template>
  <dialog
    ref="dialog"
    aria-labelledby="update-title"
    aria-describedby="update-description"
    class="m-auto max-h-[90dvh] w-[min(26rem,calc(100%-2rem))] rounded-z-modal border-0 bg-z-modal-bg p-5 text-z-text shadow-z-modal backdrop:bg-z-bg-mask sm:p-6"
    closedby="none"
    @cancel.prevent
    @close="showUpdate"
    @keydown.esc.prevent
    @keydown.stop
  >
    <div class="flex items-start gap-3">
      <RefreshCw class="mt-1 size-5 shrink-0 text-z-primary" aria-hidden="true" />
      <div>
        <h2 id="update-title" class="m-0 text-lg leading-6 font-heavy">
          {{ t('common.frontendUpdate.title') }}
        </h2>
        <p id="update-description" class="mt-2 mb-0 text-z text-z-text-secondary">
          {{ stale ? t('common.frontendUpdate.stale') : t('common.frontendUpdate.description') }}
        </p>
      </div>
    </div>
    <details v-if="auth.isAuthenticated && drafts.length" class="mt-4 text-z-sm">
      <summary class="cursor-pointer text-z-text-secondary">
        {{ t('common.frontendUpdate.drafts') }}
      </summary>
      <pre v-for="(draft, index) in drafts" :key="index" class="mt-2 max-h-32 overflow-auto rounded-z-sm bg-z-fill-tertiary p-2 whitespace-pre-wrap wrap-anywhere select-text">{{ draft }}</pre>
    </details>
    <div class="mt-5 flex justify-end">
      <ZButton type="primary" @click="refresh">
        {{ t('common.frontendUpdate.refresh') }}
      </ZButton>
    </div>
  </dialog>
</template>
