// Connects a plugin's page to MCS. The page loads it with <script src="../mcs.js"></script>; then:
//   mcs.on("init", (m) => ...)      m.theme (colors), m.running (is its service running?); again on a change
//   mcs.on("service", (m) => ...)   m.data: what the service sent its page
//   mcs.on("closed", () => ...)     MCS closed, or the plugin was turned off
//   mcs.send(data)                  any JSON for the service, which gets it as a "page" message
(() => {
  const base = document.currentScript.src;
  const handlers = {};
  let init = null;
  const tell = (m) => (handlers[m.type] ?? []).forEach((f) => f(m));
  const events = new EventSource(new URL("events", base));
  events.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.type === "init") init = m;
    tell(m);
  };
  events.onerror = () => tell({ type: "closed" });
  window.mcs = {
    on(type, f) {
      (handlers[type] ??= []).push(f);
      if (type === "init" && init) f(init);
    },
    async send(data) {
      const r = await fetch(new URL("send", base), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(data ?? null),
      });
      if (!r.ok) throw new Error(await r.text());
    },
  };
})();
