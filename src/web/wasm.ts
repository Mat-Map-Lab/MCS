// The web planner's Rust side: crates/mcs-web compiled to WebAssembly (scripts/build-wasm.mjs
// copies it to src/web/wasm/). Plain WebAssembly, no glue: copy the command and its input in,
// call, copy the JSON answer out (see crates/mcs-web/src/lib.rs).
import { t } from "@lingui/core/macro";
import wasmUrl from "./wasm/mcs_web.wasm?url";

interface Exports {
  memory: WebAssembly.Memory;
  mcs_alloc(len: number): number;
  mcs_free(ptr: number, len: number): void;
  mcs_call(cmd: number, cmdLen: number, input: number, inputLen: number): number;
  mcs_answer(): number;
}

let loading: Promise<Exports> | null = null;

/** Load the module (once; again after a failure). */
export function load(): Promise<Exports> {
  loading ??= (async () => {
    const res = await fetch(wasmUrl);
    if (!res.ok) {
      const status = res.status;
      throw t`the planner's mission module did not load (${status})`;
    }
    const { instance } = await WebAssembly.instantiate(await res.arrayBuffer(), {});
    return instance.exports as unknown as Exports;
  })();
  loading.catch(() => (loading = null)); // try again next time
  return loading;
}

/** Run a mcs-web command (`crates/mcs-web/src/lib.rs` says what each takes): its answer, or a
 *  rejection with the error text. */
export async function wasmCall<T>(command: string, input: Uint8Array | string = new Uint8Array()): Promise<T> {
  const w = await load();
  const put = (bytes: Uint8Array) => {
    const ptr = w.mcs_alloc(bytes.length);
    new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
    return ptr;
  };
  const enc = new TextEncoder();
  const cmd = enc.encode(command);
  const data = typeof input === "string" ? enc.encode(input) : input;
  const c = put(cmd);
  const i = put(data);
  try {
    const len = w.mcs_call(c, cmd.length, i, data.length);
    // Read only after the call: memory may have grown (a new buffer).
    const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer, w.mcs_answer(), len));
    const answer = JSON.parse(text) as { ok: T } | { err: string };
    if ("err" in answer) throw answer.err;
    return answer.ok;
  } finally {
    w.mcs_free(c, cmd.length);
    w.mcs_free(i, data.length);
  }
}
