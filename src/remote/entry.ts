// mcs-remote.js: a web browser showing another PC's MCS (SETTINGS > GCS Relay > Web browser). MCS
// serves it two ways (src-tauri/src/remote/server.rs):
// - paired already: index.html with this script first, which puts the bridge in (bridge.ts)
//   before the app's own script runs; the app then starts as on the desktop;
// - not yet: a page of its own (<body data-mcs-pair>), where this asks for the pairing code shown
//   on the GCS Relay page, then reloads into the app.
// Built as a file of its own (vite.config.ts), importing nothing of the app.
import { PAGE_HEADER, installBridge } from "./bridge";

/** The pairing page: plain DOM (the app's styles aren't loaded here), the theme's colors when set. */
function askForCode() {
  const root = document.getElementById("root") ?? document.body;
  const form = document.createElement("form");
  form.style.cssText =
    "max-width:340px;margin:12vh auto 0;padding:24px;font:15px system-ui,sans-serif;color:var(--text,#e6e6e6);display:flex;flex-direction:column;gap:12px";
  const title = document.createElement("h1");
  title.textContent = "MCS";
  title.style.cssText = "margin:0;font-size:22px";
  const help = document.createElement("p");
  help.textContent = "Enter the pairing code shown on the MCS PC, in SETTINGS > GCS Relay under its Web browser endpoint.";
  help.style.cssText = "margin:0;color:var(--text-muted,#a0a4a8)";
  const input = document.createElement("input");
  Object.assign(input, { inputMode: "numeric", autocomplete: "one-time-code", maxLength: 7, placeholder: "123 456", required: true });
  input.setAttribute("aria-label", "Pairing code");
  input.style.cssText = "font:24px monospace;letter-spacing:4px;padding:8px;text-align:center";
  const button = document.createElement("button");
  button.type = "submit";
  button.textContent = "Connect";
  button.style.cssText = "padding:8px;font-size:15px";
  const error = document.createElement("p");
  error.setAttribute("role", "alert");
  error.style.cssText = "margin:0;min-height:1.4em;color:var(--danger,#e06c6c)";
  form.append(title, help, input, button, error);
  root.append(form);
  input.focus();
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    button.disabled = true;
    error.textContent = "";
    void fetch("/mcs/pair", { method: "POST", headers: { "Content-Type": "application/json", ...PAGE_HEADER }, body: JSON.stringify({ code: input.value }) })
      .then(async (r) => {
        if (!r.ok) throw ((await r.json().catch(() => ({}))) as { err?: string }).err ?? `MCS answered ${r.status}`;
        location.reload();
      })
      .catch((err: unknown) => {
        error.textContent = String(err);
        button.disabled = false;
        input.select();
      });
  });
}

if (document.body.hasAttribute("data-mcs-pair")) askForCode();
else installBridge();
