// `@tauri-apps/plugin-dialog` in the web planner: the browser's file picker, save picker (or a
// download) and confirm / alert boxes. A picked file is read into memory (src/web/files.ts) and
// its name returned as the "path" the commands then read.
import { t } from "@lingui/core/macro";
import { desktopOnly } from "../../core/platform";
import { addPickedFile, addSaveTarget } from "../files";

export interface DialogFilter {
  name: string;
  extensions: string[];
}
export interface OpenDialogOptions {
  title?: string;
  filters?: DialogFilter[];
  defaultPath?: string;
  multiple?: boolean;
  directory?: boolean;
}
export interface SaveDialogOptions {
  title?: string;
  filters?: DialogFilter[];
  defaultPath?: string;
}
export interface MessageDialogOptions {
  title?: string;
  kind?: "info" | "warning" | "error";
  okLabel?: string;
  cancelLabel?: string;
}

const accept = (filters?: DialogFilter[]) => (filters ?? []).flatMap((f) => f.extensions.filter((e) => e !== "*").map((e) => `.${e}`)).join(",");

/** Pick one or more files; resolves to their path(s), or null when the user cancels. */
export function open(options: OpenDialogOptions = {}): Promise<string | string[] | null> {
  if (options.directory) return Promise.reject(desktopOnly(t`Choosing a folder`));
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
    input.addEventListener("change", async () => {
      input.remove();
      try {
        const picked = await Promise.all([...(input.files ?? [])].map(async (f) => addPickedFile(f.name, new Uint8Array(await f.arrayBuffer()))));
        resolve(picked.length === 0 ? null : options.multiple ? picked : picked[0]);
      } catch (e) {
        reject(String(e));
      }
    });
    document.body.append(input);
    input.click();
  });
}

/** The save picker (Chromium browsers) or, elsewhere, the suggested name (the file is then
 *  downloaded when written). Null when the user cancels. */
export async function save(options: SaveDialogOptions = {}): Promise<string | null> {
  const suggested = (options.defaultPath ?? "").split(/[\\/]/).pop() || "untitled";
  const picker = (window as unknown as { showSaveFilePicker?: (o: unknown) => Promise<FileSystemFileHandle> }).showSaveFilePicker;
  if (!picker) return addSaveTarget(suggested, null);
  try {
    const types = (options.filters ?? [])
      .map((f) => ({ description: f.name, accept: { "application/octet-stream": f.extensions.filter((e) => e !== "*").map((e) => `.${e}`) } }))
      .filter((t) => t.accept["application/octet-stream"].length > 0);
    const handle = await picker.call(window, { suggestedName: suggested, ...(types.length ? { types } : {}) });
    return addSaveTarget(handle.name, handle);
  } catch (e) {
    if (e instanceof DOMException && e.name === "AbortError") return null;
    // Refused (e.g. inside a frame): download it instead.
    return addSaveTarget(suggested, null);
  }
}

const withTitle = (text: string, o?: string | MessageDialogOptions) => {
  const title = typeof o === "string" ? o : o?.title;
  return title ? `${title}\n\n${text}` : text;
};

export function ask(text: string, options?: string | MessageDialogOptions): Promise<boolean> {
  return Promise.resolve(window.confirm(withTitle(text, options)));
}

export const confirm = ask;

export function message(text: string, options?: string | MessageDialogOptions): Promise<void> {
  window.alert(withTitle(text, options));
  return Promise.resolve();
}
