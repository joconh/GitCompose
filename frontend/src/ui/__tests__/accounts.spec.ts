import { describe, expect, it } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import AccountMenu from '../components/AccountMenu.vue'
import AuditModal from '../components/AuditModal.vue'
import ContainersTab from '../components/detail/ContainersTab.vue'
import HistoryTab from '../components/detail/HistoryTab.vue'
import LoginForm from '../components/LoginForm.vue'
import PasswordForm from '../components/PasswordForm.vue'
import ServiceCard from '../components/ServiceCard.vue'
import StatusCard from '../components/StatusCard.vue'
import UsersModal from '../components/UsersModal.vue'
import HomeView from '../views/HomeView.vue'
import ServiceDetailView from '../views/ServiceDetailView.vue'
import App from '../App.vue'
import { useAuthStore } from '../stores/auth'
import { aContainer, anAccount, button, fakeGateways, render } from './fakes'

const withAccounts = (oidcName: string | null = null) => {
  const fakes = fakeGateways()
  fakes.gateways.auth.options.mockResolvedValue({ users: true, passwordLogin: true, oidcName })
  fakes.gateways.auth.whoAmI.mockResolvedValue(null)
  return fakes
}

describe('LoginForm', () => {
  it('asks for a username and password when accounts exist, and offers the admin token', async () => {
    const fakes = withAccounts()
    const { wrapper, gateways } = await render(LoginForm, { fakes })
    expect(wrapper.find('input[autocomplete="username"]').exists()).toBe(true)
    await wrapper.find('input[autocomplete="username"]').setValue('ana')
    await wrapper.find('input[type="password"]').setValue('a long enough password')
    gateways.auth.whoAmI.mockResolvedValue({ username: 'ana', role: 'viewer', source: 'local', mustChange: false })
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(gateways.auth.login).toHaveBeenCalledWith({ username: 'ana', password: 'a long enough password' })
    expect(useAuthStore().state).toBe('in')

    await button(wrapper, 'Use the admin token').trigger('click')
    expect(wrapper.text()).toContain('Admin token')
    expect(wrapper.find('input[autocomplete="username"]').exists()).toBe(false)
  })

  it('asks only for the token when there are no accounts', async () => {
    const { wrapper } = await render(LoginForm)
    expect(wrapper.text()).toContain('Admin token')
    expect(wrapper.find('[data-testid="switch-login"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="oidc-login"]').exists()).toBe(false)
  })

  it('offers sign-in through the identity provider and shows why it failed', async () => {
    window.history.replaceState(null, '', '/?login_error=None%20of%20your%20groups%20gives%20access')
    const { wrapper } = await render(LoginForm, { fakes: withAccounts('Acme SSO') })
    const link = wrapper.find('[data-testid="oidc-login"]')
    expect(link.text()).toBe('Sign in with Acme SSO')
    expect(link.attributes('href')).toBe('/api/v1/oidc/login')
    expect(wrapper.find('[data-testid="login-error"]').text()).toBe('None of your groups gives access')
    expect(window.location.search).toBe('')
  })

  it('says the username or password was wrong, not which', async () => {
    const fakes = withAccounts()
    fakes.gateways.auth.login.mockRejectedValue(new Error('x'))
    const { wrapper } = await render(LoginForm, { fakes })
    await wrapper.find('input[autocomplete="username"]').setValue('ana')
    await wrapper.find('input[type="password"]').setValue('x')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(wrapper.find('[data-testid="login-error"]').text()).toContain('username and password')
  })

  it('hides the password form when it is switched off', async () => {
    const fakes = withAccounts()
    fakes.gateways.auth.options.mockResolvedValue({ users: true, passwordLogin: false, oidcName: 'SSO' })
    const { wrapper } = await render(LoginForm, { fakes })
    expect(wrapper.find('input[autocomplete="username"]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Admin token')
  })
})

describe('the password change', () => {
  it('checks the two new passwords match and sends the change', async () => {
    const { wrapper, gateways } = await render(PasswordForm)
    const [current, replacement, again] = wrapper.findAll('input')
    await current.setValue('old password!!')
    await replacement.setValue('a brand new password')
    await again.setValue('something else here')
    await wrapper.find('form').trigger('submit')
    expect(gateways.auth.changePassword).not.toHaveBeenCalled()
    expect(wrapper.find('[data-testid="password-error"]').text()).toContain('differ')
    await again.setValue('a brand new password')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(gateways.auth.changePassword).toHaveBeenCalledWith('old password!!', 'a brand new password')
    expect(wrapper.emitted('done')).toHaveLength(1)
  })

  it('shows why the server refused', async () => {
    const fakes = fakeGateways()
    fakes.gateways.auth.changePassword.mockRejectedValue(new Error('The current password is wrong'))
    const { wrapper } = await render(PasswordForm, { fakes, props: { forced: true } })
    expect(wrapper.find('[data-testid="forced-change"]').exists()).toBe(true)
    const [current, replacement, again] = wrapper.findAll('input')
    await current.setValue('x')
    await replacement.setValue('a brand new password')
    await again.setValue('a brand new password')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(wrapper.find('[data-testid="password-error"]').text()).toBe('The current password is wrong')
    expect(wrapper.emitted('done')).toBeUndefined()
  })

  it('is all a person with a temporary password sees until they choose their own', async () => {
    const fakes = fakeGateways()
    fakes.gateways.auth.whoAmI.mockResolvedValue({ username: 'ana', role: 'operator', source: 'local', mustChange: true })
    const { wrapper, gateways } = await render(App, { fakes })
    expect(useAuthStore().state).toBe('change')
    expect(wrapper.find('[data-testid="forced-change"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="account-menu"]').exists()).toBe(false)
    expect(gateways.services.listServices).not.toHaveBeenCalled()

    gateways.auth.whoAmI.mockResolvedValue({ username: 'ana', role: 'operator', source: 'local', mustChange: false })
    const [current, replacement, again] = wrapper.findAll('input')
    await current.setValue('temporary password')
    await replacement.setValue('a brand new password')
    await again.setValue('a brand new password')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(useAuthStore().state).toBe('in')
  })
})

describe('AccountMenu', () => {
  it('shows who is signed in, with the administrator tools only for administrators', async () => {
    const admin = await render(AccountMenu, { role: 'admin' })
    expect(admin.wrapper.find('[data-testid="who"]').text()).toBe('tester · Admin')
    expect(admin.wrapper.text()).toContain('Users')
    expect(admin.wrapper.text()).toContain('Audit log')
    expect(admin.wrapper.text()).toContain('Change password')

    const viewer = await render(AccountMenu, { role: 'viewer' })
    expect(viewer.wrapper.text()).not.toContain('Users')
    expect(viewer.wrapper.text()).not.toContain('Audit log')
    expect(viewer.wrapper.text()).toContain('Log out')
  })
})

describe('UsersModal', () => {
  const open = async (fakes = fakeGateways()) => {
    const rendered = await render(UsersModal, { props: { isOpen: false }, attach: true, fakes })
    await rendered.wrapper.setProps({ isOpen: true })
    await flushPromises()
    return rendered
  }

  it('says what happens before there are users', async () => {
    const { wrapper } = await open()
    expect(wrapper.find('[data-testid="users-empty"]').text()).toContain('admin token')
    wrapper.unmount()
  })

  it('lists the users and creates one with a temporary password', async () => {
    const fakes = fakeGateways()
    fakes.gateways.accounts.list.mockResolvedValue([anAccount(), anAccount({ id: 2, username: 'bo', source: 'oidc', role: 'viewer' })])
    const { wrapper, gateways } = await open(fakes)
    expect(wrapper.findAll('[data-testid="user"]')).toHaveLength(2)
    expect(wrapper.text()).toContain('OIDC')

    const [name, password] = wrapper.findAll('form input')
    await name.setValue('cy')
    await password.setValue('temporary password')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(gateways.accounts.create).toHaveBeenCalledWith('cy', 'temporary password', 'viewer')
    expect(gateways.accounts.list).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })

  it('changes a role, disables, and deletes only after a confirmation', async () => {
    const fakes = fakeGateways()
    fakes.gateways.accounts.list.mockResolvedValue([anAccount()])
    const { wrapper, gateways } = await open(fakes)
    await wrapper.find('select[aria-label="Role of ana"]').setValue('admin')
    expect(gateways.accounts.update).toHaveBeenCalledWith(1, { role: 'admin' })
    await button(wrapper, 'Disable').trigger('click')
    expect(gateways.accounts.update).toHaveBeenCalledWith(1, { disabled: true })

    await wrapper.findAll('button').find((b) => b.text() === 'Delete')!.trigger('click')
    expect(gateways.accounts.remove).not.toHaveBeenCalled()
    await wrapper.find('[data-testid="confirm-delete"]').trigger('click')
    await flushPromises()
    expect(gateways.accounts.remove).toHaveBeenCalledWith(1)
    wrapper.unmount()
  })

  it('resets a password, and has none to reset for an OIDC user', async () => {
    const fakes = fakeGateways()
    fakes.gateways.accounts.list.mockResolvedValue([anAccount(), anAccount({ id: 2, username: 'bo', source: 'oidc' })])
    const { wrapper, gateways } = await open(fakes)
    expect(wrapper.findAll('button').filter((b) => b.text() === 'Reset password')).toHaveLength(1)
    await button(wrapper, 'Reset password').trigger('click')
    const field = wrapper.findAll('li form input')[0]
    await field.setValue('another temporary one')
    await wrapper.find('li form').trigger('submit')
    await flushPromises()
    expect(gateways.accounts.resetPassword).toHaveBeenCalledWith(1, 'another temporary one')
    wrapper.unmount()
  })

  it('shows what the server refused, such as removing the last administrator', async () => {
    const fakes = fakeGateways()
    fakes.gateways.accounts.list.mockResolvedValue([anAccount({ role: 'admin' })])
    fakes.gateways.accounts.remove.mockRejectedValue(new Error('This is the last administrator; make another one first'))
    const { wrapper } = await open(fakes)
    await wrapper.findAll('button').find((b) => b.text() === 'Delete')!.trigger('click')
    await wrapper.find('[data-testid="confirm-delete"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="users-error"]').text()).toContain('last administrator')
    wrapper.unmount()
  })
})

describe('AuditModal', () => {
  it('lists what was done and by whom', async () => {
    const fakes = fakeGateways()
    fakes.gateways.accounts.audit.mockResolvedValue([
      { at: '2026-12-20T10:00:00Z', actor: 'ana', action: 'POST /system/prune', target: '/system/prune', outcome: 'failed' },
      { at: '2026-12-20T09:00:00Z', actor: 'bo', action: 'POST /sync', target: '/sync', outcome: 'ok' },
    ])
    const { wrapper } = await render(AuditModal, { props: { isOpen: false }, attach: true, fakes })
    await wrapper.setProps({ isOpen: true })
    await flushPromises()
    const rows = wrapper.findAll('[data-testid="audit-entry"]')
    expect(rows).toHaveLength(2)
    expect(rows[0].text()).toContain('ana')
    expect(rows[0].text()).toContain('refused or failed')
    expect(rows[1].text()).toContain('ok')
    wrapper.unmount()
  })
})

describe('what each role is shown', () => {
  it('hides Force Sync and Preview from a viewer', async () => {
    const viewer = await render(StatusCard, { role: 'viewer' })
    expect(viewer.wrapper.text()).not.toContain('Force Sync')
    expect(viewer.wrapper.text()).not.toContain('Preview')
    const operator = await render(StatusCard, { role: 'operator' })
    expect(operator.wrapper.text()).toContain('Force Sync')
  })

  it('shows system maintenance only to an administrator', async () => {
    expect((await render(HomeView, { role: 'operator' })).wrapper.text()).not.toContain('System Maintenance')
    expect((await render(HomeView, { role: 'admin' })).wrapper.text()).toContain('System Maintenance')
  })

  it('hides Redeploy on a card from a viewer', async () => {
    const service = { name: 'web', status: 'running', lastUpdated: null }
    expect((await render(ServiceCard, { role: 'viewer', props: { service } })).wrapper.text()).not.toContain('Redeploy')
    expect((await render(ServiceCard, { role: 'operator', props: { service } })).wrapper.text()).toContain('Redeploy')
  })

  it('gives a viewer only the tabs that show no logs, files or secrets', async () => {
    const viewer = await render(ServiceDetailView, { role: 'viewer', path: '/service/web' })
    const labels = viewer.wrapper.findAll('nav button').map((b) => b.text())
    expect(labels).toEqual(['Containers', 'History'])
    expect(viewer.wrapper.text()).not.toContain('Redeploy')
    // It does not even ask for what it cannot have.
    expect(viewer.gateways.actions.list).not.toHaveBeenCalled()

    const operator = await render(ServiceDetailView, { role: 'operator', path: '/service/web' })
    const all = operator.wrapper.findAll('nav button').map((b) => b.text())
    expect(all).toEqual(expect.arrayContaining(['Secrets', 'Files', 'Diff', 'Logs']))
    expect(operator.wrapper.text()).toContain('Redeploy')
  })

  it('hides container controls from a viewer', async () => {
    const props = { containers: [aContainer({ state: 'running' })] }
    expect((await render(ContainersTab, { role: 'viewer', props })).wrapper.find('button[title="Stop"]').exists()).toBe(false)
    expect((await render(ContainersTab, { role: 'operator', props })).wrapper.find('button[title="Stop"]').exists()).toBe(true)
  })

  it('hides roll back from a viewer', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.listDeploys.mockResolvedValue([
      { service: 'web', commit: 'abc', trigger: 'sync', startedAt: '2026-12-20T10:00:00Z', finishedAt: '2026-12-20T10:00:05Z', outcome: 'succeeded', output: '' },
      { service: 'web', commit: 'def', trigger: 'sync', startedAt: '2026-12-20T09:00:00Z', finishedAt: '2026-12-20T09:00:05Z', outcome: 'succeeded', output: '' },
    ])
    const props = { service: 'web' }
    expect((await render(HistoryTab, { role: 'viewer', props, fakes })).wrapper.find('[data-testid="rollback"]').exists()).toBe(false)
    expect((await render(HistoryTab, { role: 'operator', props, fakes })).wrapper.find('[data-testid="rollback"]').exists()).toBe(true)
  })
})
