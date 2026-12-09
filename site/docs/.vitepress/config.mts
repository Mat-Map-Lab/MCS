import { defineConfig } from 'vitepress'

export default defineConfig({
  title: 'MCS',
  description: 'Mission Control System: a fast, crash-resistant ground control station for ArduPilot and PX4',
  base: '/MCS/',
  cleanUrls: true,
  // The web planner (/MCS/plan/) and the web demo (/MCS/demo/) are MCS's own UI, built and copied
  // in by .github/workflows/pages.yml, not pages of this site: links to them are not dead, and open
  // them as a whole page (target _self, so VitePress's router doesn't try to show them).
  ignoreDeadLinks: [/^\/plan\//, /^\/demo\//],
  lastUpdated: true,
  head: [['link', { rel: 'icon', href: '/MCS/logo.svg' }]],
  themeConfig: {
    logo: '/logo.svg',
    nav: [
      { text: 'Guide', link: '/guide/getting-started' },
      { text: 'Plan in your browser', link: '/plan/', target: '_self' },
      { text: 'Try the demo', link: '/demo/', target: '_self' },
      { text: 'Download', link: '/download' },
    ],
    sidebar: {
      '/guide/': [
        {
          text: 'Guide',
          items: [
            { text: 'Getting started', link: '/guide/getting-started' },
            { text: 'Web planner', link: '/guide/web-planner' },
            { text: 'Web demo', link: '/guide/web-demo' },
            { text: 'Safety', link: '/guide/safety' },
          ],
        },
      ],
    },
    search: { provider: 'local' },
    socialLinks: [{ icon: 'github', link: 'https://github.com/Mat-Map-Lab/MCS' }],
    editLink: {
      pattern: 'https://github.com/Mat-Map-Lab/MCS/edit/main/site/docs/:path',
      text: 'Edit this page on GitHub',
    },
    footer: {
      message: 'Released under the GPL-3.0-or-later license. Not certified for any use; no warranty.',
    },
  },
})
