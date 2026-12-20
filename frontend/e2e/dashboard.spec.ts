import { test, expect, type Page } from '@playwright/test'

/** The API is stubbed, so these tests never touch a real server. */
async function stubApi(page: Page, { loggedIn = true } = {}) {
  const calls: string[] = []
  let session = loggedIn
  const responses: Record<string, unknown> = {
    '/api/v1/status': { version: '1.1.0', is_running: true, last_sync: null, last_commit: { hash: 'abcdef123', message: 'init' } },
    '/api/v1/services': [{ name: 'web', status: 'running', last_updated: null }],
    '/api/v1/services/web/containers': [{
      id: 'abc', name: 'web-1', status: 'running', state: 'running', uptime: '5m', image: 'nginx:1',
      ports: '80/tcp', created: '', migration_enabled: false,
    }],
    '/api/v1/auth/config': { users: false, password_login: true, oidc: null },
    '/api/v1/services/web/actions': [],
    '/api/v1/system/usage': {
      images: { count: 1, bytes: 2048 }, containers: { count: 0, bytes: 0 }, volumes: { count: 0, bytes: 0 },
    },
  }
  await page.route((url) => url.pathname.startsWith('/api/'), async (route) => {
    const path = new URL(route.request().url()).pathname
    const method = route.request().method()
    calls.push(`${method} ${path}`)
    if (path === '/api/v1/session') {
      if (method === 'POST') {
        session = true
        return route.fulfill({ status: 204 })
      }
      return session
        ? route.fulfill({ json: { username: 'tester', role: 'admin', source: 'token', must_change: false } })
        : route.fulfill({ status: 401 })
    }
    await route.fulfill({ json: responses[path] ?? {} })
  })
  await page.routeWebSocket(/\/logs$/, (ws) => ws.send('hello from web-1\n'))
  await page.routeWebSocket(/\/stats$/, (ws) =>
    ws.send(JSON.stringify({ cpu: 12.5, memory: 2048, memory_limit: 4096 })))
  return calls
}

test('asks for the admin token before showing anything', async ({ page }) => {
  await stubApi(page, { loggedIn: false })
  await page.goto('/')
  await page.getByLabel('Admin token').fill('secret')
  await page.getByRole('button', { name: 'Log in' }).click()
  await expect(page.getByRole('heading', { name: 'Git-Compose Dashboard' })).toBeVisible()
})

test('dashboard loads and displays title', async ({ page }) => {
  await stubApi(page)
  await page.goto('/')
  await expect(page).toHaveTitle(/Git-Compose/)
  await expect(page.getByRole('heading', { name: 'Git-Compose Dashboard' })).toBeVisible()
})

test('system maintenance modal opens', async ({ page }) => {
  await stubApi(page)
  await page.goto('/')
  await page.getByRole('button', { name: 'System Maintenance' }).click()
  await expect(page.getByRole('heading', { name: 'System Maintenance' })).toBeVisible()
  await page.getByRole('button', { name: 'Close' }).click()
  await expect(page.getByRole('heading', { name: 'System Maintenance' })).not.toBeVisible()
})

test('redeploy, open a service, watch stats and logs, go back', async ({ page }) => {
  const calls = await stubApi(page)
  await page.goto('/')
  await page.getByRole('button', { name: 'Redeploy' }).click()
  await expect.poll(() => calls).toContain('POST /api/v1/services/web/deployments')

  await page.getByRole('heading', { name: 'web', exact: true }).click()
  await expect(page).toHaveURL(/\/service\/web/)
  await expect(page.getByText('web-1')).toBeVisible()
  await expect(page.getByText('12.5%')).toBeVisible()

  await page.getByRole('button', { name: 'Logs' }).click()
  await expect(page.locator('.xterm-rows')).toContainText('hello from web-1')

  await page.getByRole('button', { name: 'Back' }).click()
  await expect(page).toHaveURL('/')
})
