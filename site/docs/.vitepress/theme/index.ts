import DefaultTheme from 'vitepress/theme'
import Downloads from './Downloads.vue'
import './custom.css'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    app.component('Downloads', Downloads)
  },
}
