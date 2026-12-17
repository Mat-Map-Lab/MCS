// A web browser showing another PC's MCS (SYSTEM > GCS Relay > Web browser): what the WebView gives
// the desktop app, `window.__TAURI_INTERNALS__`, stood in for over HTTP, so the app runs unchanged
// (src/core/api.ts and events.ts call Tauri as always). MCS's side is src-tauri/src/remote.
//
// - Commands: POST /mcs/invoke, run there by Tauri's own handler when the endpoint's access allows
//   (Monitor: only what reads; never what changes MCS on that PC).
// - Events: one server-sent event stream (/mcs/events), each to the listeners of its name.
// - Dialogs are the browser's: a picked file is sent to MCS (/mcs/upload) and its path there is
//   what the app passes on; a file saved is written there by the command, then downloaded.
// - The kept plan (PLAN's autosave) is this browser's own, in its storage: a browser never
//   replaces the plan the PC keeps.
//
// No imports from the app: MCS puts this file first in index.html (entry.ts), so it is in place
// before the app's modules load; the app shares its types only.

/** What MCS says about this browser's session (GET /mcs/session). */
export interface RemoteSession {
  access: "monitor" | "control";
  /** This browser's folder on the MCS PC: its uploads, its saves before they are downloaded. */
  dir: string;
  /** The path separator there. */
  sep: string;
  /** The PC's name, when known. */
  pc: string;
}

/** Shared with the app (window.__MCS_REMOTE__): the session and whether events arrive. */
export interface RemoteState {
  /** Null until MCS has said (a moment after the page starts). */
  session: RemoteSession | null;
  /** The event stream is open (false: reconnecting). */
  online: boolean;
  /** Called when `online` changes or the session ends. */
  onChange: Set<() => void>;
  /** The MCS PC disconnected this browser, or the endpoint closed: pair again. */
  ended: boolean;
  /** Sign this browser out (it pairs again next time). */
  leave: () => Promise<void>;
}

type Args = Record<string, unknown>;
type Fetch = typeof fetch;

/** The header MCS wants on every request that changes something (a check against other sites). */
export const PAGE_HEADER = { "X-MCS-Remote": "1" };

/** Commands that write a file, and the argument naming it: one written in this browser's folder
 *  (a save, an export, each file of a Mission Planner set, an uploaded file saved again) is then
 *  downloaded, every time. */
const WRITES: Record<string, string> = {
  plan_save_file: "path",
  plan_export: "path",
  mission_save_file: "path",
  params_save_file: "path",
  text_file_write: "path",
  ftp_download: "dest",
};

/** How often the session is asked for again: a change of access, or a disconnect, shows within it. */
export const SESSION_CHECK_MS = 5000;

/** Where the kept plan is, in this browser's storage. */
export const PLAN_KEY = "remote.plan.v1";
const PLAN_ASIDE_KEY = "remote.plan.aside.v1";

/** Install the bridge (at once: the app's calls queue on it), then ask MCS for the session.
 *  `fetchImpl` and `EventSourceImpl`: the browser's (tests pass their own). Returns the shared state. */
export function installBridge(fetchImpl: Fetch = fetch.bind(window), EventSourceImpl: typeof EventSource = EventSource): RemoteState {
  const callbacks = new Map<number, (data: unknown) => void>();
  let nextCallback = 1;
  /** Event name → listener id → callback id. */
  const listeners = new Map<string, Map<number, number>>();
  let nextListener = 1;

  const state: RemoteState = {
    session: null,
    online: false,
    onChange: new Set(),
    ended: false,
    leave: async () => {
      await fetchImpl("/mcs/leave", { method: "POST", headers: PAGE_HEADER }).catch(() => {});
      location.reload();
    },
  };
  const changed = () => state.onChange.forEach((f) => f());

  const deliver = (event: string, payload: unknown) => {
    for (const [id, cb] of listeners.get(event) ?? []) callbacks.get(cb)?.({ event, id, payload });
  };

  async function send(cmd: string, args: Args): Promise<unknown> {
    let r: Response;
    try {
      r = await fetchImpl("/mcs/invoke", {
        method: "POST",
        headers: { "Content-Type": "application/json", ...PAGE_HEADER },
        body: JSON.stringify({ cmd, args }),
      });
    } catch {
      throw "MCS can't be reached from this browser (the connection to the MCS PC is down)";
    }
    if (r.status === 401) {
      endSession();
      throw "this browser isn't paired with MCS any more";
    }
    const answer = (await r.json().catch(() => ({ err: `MCS answered ${r.status}` }))) as { ok?: unknown; err?: unknown };
    if ("err" in answer) throw answer.err;
    await downloadWritten(cmd, args);
    return answer.ok ?? null;
  }

  /** The file a command wrote in this browser's folder, brought here and handed to the browser
   *  to keep. Only then has it been saved: if it can't be fetched, the command fails (so PLAN
   *  doesn't mark the plan saved). */
  async function downloadWritten(cmd: string, args: Args) {
    const path = args[WRITES[cmd] ?? ""];
    if (typeof path !== "string") return;
    // Its folder is needed to tell: asked for now if MCS hasn't said yet (a write it can't place
    // fails rather than passing as saved).
    let s = state.session;
    if (!s) {
      try {
        s = await askSession();
      } catch {
        throw "MCS wrote the file, but this browser couldn't reach it to download it: nothing was saved here";
      }
    }
    if (!path.startsWith(s.dir + s.sep) || path.slice(s.dir.length + 1).includes(s.sep)) return;
    const name = path.split(/[\\/]/).pop() ?? "file";
    let blob: Blob;
    try {
      const r = await fetchImpl(`/mcs/download?path=${encodeURIComponent(path)}`);
      if (!r.ok) throw r.status;
      blob = await r.blob();
    } catch {
      throw `MCS wrote ${name}, but this browser couldn't download it: nothing was saved here`;
    }
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = name;
    a.style.display = "none";
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }

  function endSession() {
    if (state.ended) return;
    state.ended = true;
    state.online = false;
    changed();
  }

  // --------------------------------------------------------------- events

  let stream: EventSource | null = null;
  function openEvents() {
    stream?.close();
    const es = new EventSourceImpl("/mcs/events");
    stream = es;
    es.onopen = () => {
      state.online = true;
      changed();
    };
    es.onmessage = (m: MessageEvent<string>) => {
      try {
        const { event, payload } = JSON.parse(m.data) as { event: string; payload: unknown };
        deliver(event, payload);
      } catch {
        // Not an event (a comment line never arrives here).
      }
    };
    es.onerror = () => {
      if (state.online) {
        state.online = false;
        changed();
      }
      // The browser tries again by itself unless MCS refused the stream (no session any more).
      if (es.readyState === 2) {
        void fetchImpl("/mcs/session").then(
          (r) => (r.status === 401 ? endSession() : setTimeout(openEvents, 2000)),
          () => setTimeout(openEvents, 2000),
        );
      }
    };
  }

  // --------------------------------------------------------------- dialogs

  const accept = (filters?: { extensions: string[] }[]) =>
    (filters ?? []).flatMap((f) => f.extensions.filter((e) => e !== "*").map((e) => `.${e}`)).join(",");

  async function upload(file: File): Promise<string> {
    const r = await fetchImpl(`/mcs/upload?name=${encodeURIComponent(file.name)}`, { method: "POST", headers: PAGE_HEADER, body: file });
    const answer = (await r.json().catch(() => ({}))) as { path?: string; err?: string };
    if (!answer.path) throw answer.err ?? `MCS didn't take ${file.name}`;
    return answer.path;
  }

  function openDialog(options: { filters?: { extensions: string[] }[]; multiple?: boolean; directory?: boolean } = {}): Promise<string | string[] | null> {
    if (options.directory) return Promise.reject("Choosing a folder on the MCS PC isn't possible from a web browser");
    return new Promise((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = accept(options.filters);
      input.multiple = !!options.multiple;
      input.style.display = "none";
      input.addEventListener("cancel", () => {
        input.remove();
        resolve(null);
      });
      input.addEventListener("change", () => {
        input.remove();
        Promise.all([...(input.files ?? [])].map(upload)).then(
          (paths) => resolve(paths.length === 0 ? null : options.multiple ? paths : paths[0]),
          (e: unknown) => reject(String(e)),
        );
      });
      document.body.append(input);
      input.click();
    });
  }

  /** The path the command writes to (in this browser's folder); downloaded once it has. */
  async function saveDialog(options: { defaultPath?: string; filters?: { extensions: string[] }[] } = {}): Promise<string> {
    if (state.ended) throw "this browser isn't paired with MCS any more";
    const session = state.session ?? (await askSession());
    let name = (options.defaultPath ?? "").split(/[\\/]/).pop() || "untitled";
    const ext = options.filters?.[0]?.extensions.find((e) => e !== "*");
    if (ext && !name.includes(".")) name = `${name}.${ext}`;
    const safe = name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, "").replace(/^\.+/, "") || "untitled";
    return `${session.dir}${session.sep}${safe}`;
  }

  type Buttons = string | { OkCancelCustom: [string, string] } | { YesNoCancelCustom: [string, string, string] } | { OkCustom: string } | undefined;
  function messageDialog(args: { message: string; title?: string; buttons?: Buttons }): string {
    const text = args.title ? `${args.title}\n\n${args.message}` : args.message;
    const b = args.buttons;
    if (b === "YesNo") return window.confirm(text) ? "Yes" : "No";
    if (b === "OkCancel") return window.confirm(text) ? "Ok" : "Cancel";
    if (b && typeof b === "object" && "OkCancelCustom" in b) return window.confirm(text) ? b.OkCancelCustom[0] : b.OkCancelCustom[1];
    if (b && typeof b === "object" && "YesNoCancelCustom" in b) return window.confirm(text) ? b.YesNoCancelCustom[0] : b.YesNoCancelCustom[2];
    window.alert(text);
    return b && typeof b === "object" && "OkCustom" in b ? b.OkCustom : "Ok";
  }

  // --------------------------------------------------------------- the kept plan

  const keptPlan = () => {
    try {
      const text = localStorage.getItem(PLAN_KEY);
      return { plan: text ? JSON.parse(text) : null, problem: null };
    } catch {
      return { plan: null, problem: "The plan this browser kept couldn't be read." };
    }
  };

  // --------------------------------------------------------------- Tauri's calls

  async function invoke(cmd: string, args: Args = {}): Promise<unknown> {
    switch (cmd) {
      case "plugin:event|listen": {
        const { event, handler } = args as { event: string; handler: number };
        const id = nextListener++;
        if (!listeners.has(event)) listeners.set(event, new Map());
        listeners.get(event)!.set(id, handler);
        return id;
      }
      case "plugin:event|unlisten": {
        const { event, eventId } = args as { event: string; eventId: number };
        listeners.get(event)?.delete(eventId);
        return null;
      }
      case "plugin:event|emit":
      case "plugin:event|emit_to":
        deliver(String(args.event), args.payload);
        return null;
      case "plugin:dialog|open":
        return openDialog(args.options as never);
      case "plugin:dialog|save":
        return saveDialog(args.options as never);
      case "plugin:dialog|message":
        return messageDialog(args as never);
      case "plugin:opener|open_url":
        window.open(String(args.url), "_blank", "noopener");
        return null;
      case "plugin:opener|open_path":
      case "plugin:opener|reveal_item_in_dir":
        throw "Files and folders on the MCS PC open there, not in a web browser";
      // The kept plan is this browser's (bridge's header).
      case "plan_restore":
        return keptPlan();
      case "plan_autosave":
        localStorage.setItem(PLAN_KEY, JSON.stringify(args.plan));
        return null;
      case "plan_keep_aside":
        localStorage.setItem(PLAN_ASIDE_KEY, JSON.stringify(args.plan));
        return "this browser's storage";
      case "plan_startup_file":
      case "review_startup_file":
        return null;
    }
    return send(cmd, args);
  }

  const w = window as unknown as Record<string, unknown>;
  w.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback: (cb?: (data: unknown) => void, once = false) => {
      const id = nextCallback++;
      callbacks.set(id, (data) => {
        if (once) callbacks.delete(id);
        cb?.(data);
      });
      return id;
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
    runCallback: (id: number, data: unknown) => callbacks.get(id)?.(data),
    callbacks,
    convertFileSrc: (path: string, protocol = "asset") => `${location.origin}/${protocol}/${encodeURIComponent(path)}`,
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    plugins: { path: { sep: "\\", delimiter: ";" } },
  };
  // Tauri's unlisten drops the listener here first, then sends plugin:event|unlisten.
  w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (event: string, id: number) => listeners.get(event)?.delete(id) };
  w.__MCS_REMOTE__ = state;
  const askSession = () =>
    fetchImpl("/mcs/session").then(async (r) => {
      if (r.status === 401) {
        endSession();
        throw "this browser isn't paired with MCS";
      }
      const s = (await r.json()) as RemoteSession;
      if (JSON.stringify(s) !== JSON.stringify(state.session)) {
        state.session = s;
        ((w.__TAURI_INTERNALS__ as { plugins: { path: { sep: string } } }).plugins.path).sep = s.sep;
        changed();
      }
      return s;
    });
  // A first answer that doesn't come (the PC unreachable for a moment) is asked again below, and
  // by a save dialog that needs it.
  askSession().catch(() => {});
  // The endpoint's access can change on the PC at any time (it applies at once there).
  const timer = setInterval(() => {
    if (state.ended) clearInterval(timer);
    else askSession().catch(() => {});
  }, SESSION_CHECK_MS);
  openEvents();
  return state;
}
