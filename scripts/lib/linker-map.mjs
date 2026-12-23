import { readSymbol } from "./rust-symbols.mjs";

/** Rust's own crates: generic code from them (a Vec, a sort) is there for the crate that uses it. */
const STD = new Set(["std", "core", "alloc", "__rustc", "panic_unwind", "proc_macro", "compiler_builtins", "std_detect", "hashbrown"]);

/**
 * The functions in a linker map (link.exe `/MAP`), from its text: { crate, parts, bytes, piece }. A map gives
 * where each symbol starts, so a function's size is up to the next one (with the padding between them).
 * Identical functions the linker merged count once, for the first of their names.
 *
 * `piece`: not a function but a part of one: the code that cleans up in it after a panic ("?dtor$1@?0?NAME@4HA"),
 * which the compiler makes a function of its own. Labels inside functions ("$ehgcr_1_2") are skipped.
 *
 * `crate` is where the function is defined, but generic code of Rust's own library counts for the crate
 * whose types it is made for (under "(std for this crate)"), as that is what it is there for.
 */
export function readFunctions(map) {
  const sections = [...map.matchAll(/^ ([0-9a-f]{4}):([0-9a-f]{8}) ([0-9a-f]{8})H (\S+)\s+(CODE|DATA)\s*$/gm)];
  const code = sections.filter((m) => m[5] === "CODE");
  if (!code.length) throw new Error("no code sections: not a link.exe map?");
  const segment = code[0][1];
  const end = Math.max(...code.map((m) => parseInt(m[2], 16) + parseInt(m[3], 16)));

  const at = new Map();
  for (const m of map.matchAll(/^ ([0-9a-f]{4}):([0-9a-f]{8})\s+(\S.*?)\s+[0-9a-f]{16} (?:f )?\s*(?:i )?\s*(\S.*?)\s*$/gm)) {
    const address = parseInt(m[2], 16);
    if (m[1] === segment && address < end && !at.has(address) && !m[3].startsWith("$")) at.set(address, { symbol: m[3], object: m[4] });
  }
  const starts = [...at.keys()].sort((a, b) => a - b);
  const functions = [];
  if (starts[0] > 0) functions.push({ crate: "(no name)", parts: [], bytes: starts[0] });
  starts.forEach((address, i) => {
    const { symbol, object } = at.get(address);
    const of = /^\?(?:dtor|catch|filt|fin)\$\d+@\?0\?(.+)@4HA$/.exec(symbol)?.[1];
    functions.push({ ...owner(of ?? symbol, object), bytes: (starts[i + 1] ?? end) - address, piece: !!of });
  });
  return { functions, codeBytes: end };
}

function owner(symbol, object) {
  const rust = readSymbol(symbol);
  if (!rust) {
    // C, C++ or assembly in a crate ("libring-0123abcd:curve25519.o"), or the C runtime.
    const [lib, file] = object.includes(":") ? object.split(":") : ["", object];
    const crate = /^lib(.+)-[0-9a-f]{8,}$/.exec(lib)?.[1];
    return crate ? { crate, parts: ["(C and assembly)", file, symbol] } : { crate: "(C runtime and Windows)", parts: [lib || file, symbol] };
  }
  if (!STD.has(rust.crate)) return { crate: rust.crate, parts: rust.parts };
  const user = rust.crates.find((c) => !STD.has(c));
  return user ? { crate: user, parts: ["(std for this crate)", rust.crate, ...rust.parts] } : { crate: rust.crate, parts: rust.parts };
}
