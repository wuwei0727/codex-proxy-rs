import { useEventListener, useIntervalFn } from '@vueuse/core'
import { onScopeDispose, shallowRef } from 'vue'

const refreshParam = '__cpr_refresh'

// 在路由读取地址前移除临时参数，保留原查询、锚点和历史状态
function consumeRefreshMarker() {
  const url = new URL(location.href)
  const marker = url.searchParams.get(refreshParam)
  if (!marker)
    return
  url.searchParams.delete(refreshParam)
  history.replaceState(history.state, '', url)
  return marker.split('.')[0]
}

function entryHash(page: Document) {
  const src = page.querySelector('script[type="module"][src*="/assets/index-"]')?.getAttribute('src')
  return src?.match(/\/assets\/index-([\w-]+)\.js$/)?.[1]
}

const previousHash = consumeRefreshMarker()

export function useFrontendUpdate() {
  const current = entryHash(document)
  const required = shallowRef(false)
  const stale = Boolean(current && previousHash === current)
  let pending: AbortController | undefined

  async function check() {
    if (!current || pending || required.value || document.hidden)
      return

    const controller = new AbortController()
    pending = controller
    const timer = window.setTimeout(() => controller.abort(), 10000)
    try {
      // 读取部署前缀下的静态入口，登录前也能检测同一服务版本的前端更新
      const url = new URL(import.meta.env.BASE_URL, location.origin)
      url.searchParams.set('__cpr_check', String(Date.now()))
      const response = await fetch(url, { cache: 'no-store', signal: controller.signal })
      if (!response.ok || response.redirected || !response.headers.get('content-type')?.includes('text/html'))
        return
      const page = new DOMParser().parseFromString(await response.text(), 'text/html')
      const latest = entryHash(page)
      if (!controller.signal.aborted && page.getElementById('app') && latest && latest !== current)
        required.value = true
    }
    catch {
      // 部署切换或离线期间无法确认更新，保留当前页面
    }
    finally {
      window.clearTimeout(timer)
      pending = undefined
    }
  }

  function refresh() {
    const url = new URL(location.href)
    url.searchParams.set(refreshParam, `${current}.${Date.now()}`)
    location.replace(url)
  }

  if (import.meta.env.PROD && current) {
    useIntervalFn(check, 5 * 60 * 1000)
    useEventListener(document, 'visibilitychange', check)
    useEventListener(window, 'pageshow', (event) => {
      if (event.persisted)
        void check()
    })
    useEventListener(window, 'vite:preloadError', check)
    onScopeDispose(() => pending?.abort())
    void check()
  }

  return { required, stale, refresh }
}
