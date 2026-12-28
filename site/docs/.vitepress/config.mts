import { defineConfig } from "vitepress";

export default defineConfig({
  title: "MCS",
  description: "Mission Control System: a fast, crash-resistant ground control station for ArduPilot and PX4",
  base: "/MCS/",
  cleanUrls: true,
  // The web planner (/MCS/plan/) and the web demo (/MCS/demo/) are MCS's own UI, built and copied
  // in by .github/workflows/pages.yml, not pages of this site: links to them are not dead, and open
  // them as a whole page (target _self, so VitePress's router doesn't try to show them).
  ignoreDeadLinks: [/^\/plan\//, /^\/demo\//],
  lastUpdated: true,
  head: [["link", { rel: "icon", href: "/MCS/logo.svg" }]],
  themeConfig: {
    logo: "/logo.svg",
    nav: [
      { text: "Guide", link: "/guide/getting-started" },
      { text: "Plan in your browser", link: "/plan/", target: "_self" },
      { text: "Try the demo", link: "/demo/", target: "_self" },
      { text: "Download", link: "/download" },
    ],
    sidebar: {
      "/guide/": [
        {
          text: "Start here",
          items: [
            { text: "Getting started", link: "/guide/getting-started" },
            { text: "A tour of MCS", link: "/guide/tour" },
            { text: "Safety", link: "/guide/safety" },
            { text: "Troubleshooting", link: "/guide/troubleshooting" },
          ],
        },
        {
          text: "Fly",
          items: [
            { text: "FLIGHT screen", link: "/guide/flight" },
            { text: "Maps and layers", link: "/guide/maps" },
            { text: "Actions and modes", link: "/guide/actions" },
            { text: "Graphs and link quality", link: "/guide/graphs" },
            { text: "Joystick", link: "/guide/joystick" },
            { text: "Video", link: "/guide/video" },
          ],
        },
        {
          text: "Plan",
          items: [
            { text: "Missions", link: "/guide/missions" },
            { text: "Fence and rally points", link: "/guide/fence-rally" },
            { text: "3D view", link: "/guide/view-3d" },
            {
              text: "Elements",
              link: "/guide/missions#elements",
              items: [
                { text: "Surveys", link: "/guide/surveys" },
                { text: "Runways", link: "/guide/runways" },
                { text: "Ground stations", link: "/guide/ground-stations" },
                { text: "Overlays", link: "/guide/overlays" },
              ],
            },
          ],
        },
        {
          text: "Set up the vehicle",
          items: [
            { text: "Preflight and calibration", link: "/guide/calibration" },
            { text: "Outputs, failsafes and battery", link: "/guide/vehicle-setup" },
            { text: "Parameters", link: "/guide/parameters" },
            { text: "Tuning", link: "/guide/tuning" },
            { text: "Files, CAN and firmware", link: "/guide/vehicle-files" },
          ],
        },
        {
          text: "Simulate and review",
          items: [
            { text: "Simulator", link: "/guide/simulator" },
            { text: "Logs and playback", link: "/guide/logs" },
          ],
        },
        {
          text: "Make it yours",
          items: [
            { text: "Screens, panels and windows", link: "/guide/layout" },
            { text: "HUD", link: "/guide/hud" },
            { text: "Buttons and logic functions", link: "/guide/logic" },
            { text: "Settings and profiles", link: "/guide/settings" },
            { text: "Connections, relay and RTK", link: "/guide/connections" },
            { text: "Online, offline and map data", link: "/guide/online-offline" },
            { text: "Plugins", link: "/guide/plugins" },
            { text: "AI assistants", link: "/guide/ai-assistants" },
            { text: "Command line", link: "/guide/command-line" },
          ],
        },
        {
          text: "In your browser",
          items: [
            { text: "Web planner", link: "/guide/web-planner" },
            { text: "Web demo", link: "/guide/web-demo" },
          ],
        },
      ],
    },
    search: { provider: "local" },
    socialLinks: [{ icon: "github", link: "https://github.com/Mat-Map-Lab/MCS" }],
    editLink: {
      pattern: "https://github.com/Mat-Map-Lab/MCS/edit/main/site/docs/:path",
      text: "Edit this page on GitHub",
    },
    footer: {
      message: "Released under the GPL-3.0-or-later license. Not certified for any use; no warranty.",
    },
  },
});
