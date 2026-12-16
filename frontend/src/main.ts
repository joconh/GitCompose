/** Composition root: the only place that knows which adapters are in use. */
import axios from 'axios'
import { createPinia } from 'pinia'
import { createApp } from 'vue'
import { createRouter, createWebHistory } from 'vue-router'
import { apiV1 } from './adapters/http/apiV1'
import { webSocketStreams, type Socket } from './adapters/ws/streams'
import './style.css'
import App from './ui/App.vue'
import { gatewaysKey } from './ui/gateways'
import { useAuthStore } from './ui/stores/auth'
import HomeView from './ui/views/HomeView.vue'
import ServiceDetailView from './ui/views/ServiceDetailView.vue'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/', component: HomeView },
    { path: '/service/:name', component: ServiceDetailView },
  ],
})

const pinia = createPinia()
const app = createApp(App)
app.provide(gatewaysKey, {
  ...apiV1(axios.create(), () => useAuthStore(pinia).sessionLost()),
  ...webSocketStreams(window.location, (url) => new WebSocket(url) as unknown as Socket),
})
app.use(pinia).use(router).mount('#app')
