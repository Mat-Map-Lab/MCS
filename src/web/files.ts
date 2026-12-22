// Files in the web planner. A browser page can't read or write paths, so the dialogs
// (tauri/dialog.ts) stand in: a file the user picks is read into memory under its name, which
// the code then passes around as its "path"; a file saved to a name is written where the user
// chose (the save picker, in Chromium browsers) or downloaded (others).
import { t } from "@lingui/core/macro";

/** Files opened (and saved) in this page, by the name used as their path. */
const files = new Map<string, Uint8Array>();
/** Where a name chosen in the save picker is written (absent: a download). */
const targets = new Map<string, FileSystemFileHandle>();

/** The path the code sees for a file named `name`. */
export const pathOf = (name: string) => name;

export function addPickedFile(name: string, bytes: Uint8Array): string {
  files.set(name, bytes);
  // Opened, not chosen to save to: a save picked earlier under this name is another file.
  targets.delete(name);
  return pathOf(name);
}

/** Whether a save to `path` writes back to the file the user chose for it (the save picker);
 *  otherwise it would only download a copy. */
export const canWriteBack = (path: string) => targets.has(path);

export function addSaveTarget(name: string, handle: FileSystemFileHandle | null): string {
  if (handle) targets.set(name, handle);
  else targets.delete(name);
  return pathOf(name);
}

export function readBytes(path: string): Uint8Array {
  const b = files.get(path);
  if (!b) throw t`${path}: not opened in this page (open it again)`;
  return b;
}

export const readText = (path: string) => new TextDecoder().decode(readBytes(path));

export async function writeFile(path: string, contents: string | Uint8Array): Promise<void> {
  const bytes = typeof contents === "string" ? new TextEncoder().encode(contents) : contents;
  files.set(path, bytes);
  const handle = targets.get(path);
  if (handle) {
    try {
      const w = await handle.createWritable();
      await w.write(new Blob([bytes as BlobPart]));
      await w.close();
    } catch (e) {
      // Not written: this name no longer stands for that file (a later Save asks again).
      if (targets.get(path) === handle) targets.delete(path);
      throw e;
    }
    return;
  }
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "application/octet-stream" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = path.split(/[\\/]/).pop() || "download";
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
