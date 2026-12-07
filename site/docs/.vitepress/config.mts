import { defineConfig } from 'vitepress'

export default defineConfig({
  title: 'MCS',
  description: 'Mission Control System: a fast, crash-resistant ground control station for ArduPilot and PX4',
  base: '/MCS/',
  cleanUrls: true,
  lastUpdated: true,
  head: [['link', { rel: 'icon', href: '/MCS/logo.svg' }]],
  themeConfig: {
    logo: '/logo.svg',
    nav: [
      { text: 'Guide', link: '/guide/getting-started' },
      { text: 'Download', link: '/download' },
    ],
    sidebar: {
      '/guide/': [
        {
          text: 'Guide',
          items: [
            { text: 'Getting started', link: '/guide/getting-started' },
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
