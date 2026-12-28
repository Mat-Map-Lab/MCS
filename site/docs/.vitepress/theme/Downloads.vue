<script setup lang="ts">
import { ref, onMounted } from "vue";

// Every download link points at GitHub Releases: the site itself hosts no files.
// The SHA-256 of each file comes from GitHub (the asset's `digest`), not from this site.
const REPO = "Mat-Map-Lab/MCS";

type Asset = { name: string; size: number; digest?: string; browser_download_url: string; updated_at: string };
type Release = { tag_name: string; name: string; prerelease: boolean; published_at: string; html_url: string; assets: Asset[] };

const stable = ref<Release | null>(null);
const nightly = ref<Release | null>(null);
const error = ref("");
const loading = ref(true);
const copied = ref("");

const isSource = (a: Asset) => /-src\.tar\./.test(a.name);
const kind = (a: Asset) =>
  a.name.endsWith("-setup.exe")
    ? "Windows installer"
    : a.name.endsWith("-portable.zip")
      ? "Windows portable (zip, no install)"
      : a.name.endsWith(".deb")
        ? "Linux .deb (less tested)"
        : a.name.endsWith(".rpm")
          ? "Linux .rpm (less tested)"
          : a.name.endsWith("_aarch64.dmg")
            ? "macOS, Apple Silicon (untested)"
            : a.name.endsWith("_x64.dmg")
              ? "macOS, Intel (untested)"
              : a.name;
const order = (a: Asset) => ["Windows installer", "Windows portable (zip, no install)"].indexOf(kind(a)) >>> 0;
const mb = (n: number) => (n / 1048576).toFixed(1) + " MB";
const sha = (a: Asset) => (a.digest ?? "").replace(/^sha256:/, "");
const apps = (r: Release) => r.assets.filter((a) => !isSource(a)).sort((x, y) => order(x) - order(y));
const sources = (r: Release) => r.assets.filter(isSource);
const date = (s: string) => new Date(s).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
// The rolling nightly prerelease is edited in place each night (nightly.yml), so its
// published_at stays at the day it was first made: the newest file says when it was built.
const built = (r: Release) => apps(r).reduce((latest, a) => (a.updated_at > latest ? a.updated_at : latest), r.published_at);

async function copy(text: string) {
  await navigator.clipboard.writeText(text);
  copied.value = text;
  setTimeout(() => (copied.value = ""), 1500);
}

onMounted(async () => {
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases?per_page=20`);
    if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
    const all: Release[] = await res.json();
    stable.value = all.find((r) => !r.prerelease) ?? null;
    nightly.value = all.find((r) => r.tag_name === "nightly") ?? null;
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
});
</script>

<template>
  <div class="dl">
    <p v-if="loading">Looking up the latest release on GitHub…</p>
    <div v-else-if="error" class="custom-block warning">
      <p class="custom-block-title">Couldn't reach GitHub</p>
      <p>{{ error }}. Get MCS from the <a :href="`https://github.com/${REPO}/releases`">Releases page</a> instead.</p>
    </div>

    <template v-else>
      <section v-if="stable">
        <h2 id="stable">Stable: {{ stable.name }}</h2>
        <p class="meta">Released {{ date(stable.published_at) }} · <a :href="stable.html_url">release notes</a></p>
        <a v-for="a in apps(stable).slice(0, 1)" :key="a.name" class="primary" :href="a.browser_download_url">
          Download for Windows <span>{{ a.name }} · {{ mb(a.size) }}</span>
        </a>
        <table>
          <thead>
            <tr>
              <th>File</th>
              <th>Size</th>
              <th>SHA-256</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="a in apps(stable)" :key="a.name">
              <td>
                <a :href="a.browser_download_url">{{ kind(a) }}</a>
                <div class="name">{{ a.name }}</div>
              </td>
              <td>{{ mb(a.size) }}</td>
              <td>
                <button class="hash" :title="'Copy ' + sha(a)" @click="copy(sha(a))">
                  {{ copied === sha(a) ? "Copied" : sha(a).slice(0, 16) + "…" }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <section v-if="nightly">
        <h2 id="nightly">Nightly</h2>
        <div class="custom-block danger">
          <p class="custom-block-title">Untested</p>
          <p>Built automatically from the latest commit on <code>main</code>. Use it in the simulator only, never to fly a real vehicle.</p>
        </div>
        <p class="meta">Built {{ date(built(nightly)) }} · <a :href="nightly.html_url">what's in it</a></p>
        <table>
          <thead>
            <tr>
              <th>File</th>
              <th>Size</th>
              <th>SHA-256</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="a in apps(nightly)" :key="a.name">
              <td>
                <a :href="a.browser_download_url">{{ kind(a) }}</a>
                <div class="name">{{ a.name }}</div>
              </td>
              <td>{{ mb(a.size) }}</td>
              <td>
                <button class="hash" :title="'Copy ' + sha(a)" @click="copy(sha(a))">
                  {{ copied === sha(a) ? "Copied" : sha(a).slice(0, 16) + "…" }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <section v-if="stable">
        <h2 id="source">Source for bundled GPL components</h2>
        <p>The simulator bundled with MCS includes Cygwin runtime files; their source is published with every release, as the GPL requires.</p>
        <ul>
          <li v-for="a in sources(stable)" :key="a.name">
            <a :href="a.browser_download_url">{{ a.name }}</a> ({{ mb(a.size) }})
          </li>
        </ul>
      </section>
    </template>
  </div>
</template>

<style scoped>
.meta {
  color: var(--vp-c-text-2);
  margin-top: -8px;
}
.primary {
  display: inline-flex;
  flex-direction: column;
  margin: 8px 0 20px;
  padding: 12px 22px;
  border-radius: 10px;
  background: var(--vp-c-brand-3);
  color: #fff !important;
  font-weight: 600;
  text-decoration: none !important;
}
.primary span {
  font-weight: 400;
  font-size: 13px;
  opacity: 0.85;
}
.name {
  font-size: 12px;
  color: var(--vp-c-text-3);
  font-family: var(--vp-font-family-mono);
}
.hash {
  font-family: var(--vp-font-family-mono);
  font-size: 12px;
  padding: 2px 8px;
  width: 11.5em;
  text-align: left;
  border: 1px solid var(--vp-c-divider);
  border-radius: 6px;
  color: var(--vp-c-text-2);
}
.hash:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-brand-1);
}
</style>
