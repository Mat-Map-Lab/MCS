// Rust's symbol names (the "v0" scheme), as far as code size needs: which crate, module and function
// one is, and which crates its type parameters come from. Written from the published grammar:
// https://doc.rust-lang.org/rustc/symbol-mangling/v0.html

const BASIC = {
  a: "i8", b: "bool", c: "char", d: "f64", e: "str", f: "f32", h: "u8", i: "isize", j: "usize", l: "i32", m: "u32", n: "i128",
  o: "u128", s: "i16", t: "u16", u: "()", v: "...", x: "i64", y: "u64", z: "!", p: "_",
}; // prettier-ignore

class Parser {
  constructor(text) {
    this.s = text;
    this.i = 0;
    /** Crates named anywhere in it, in order. */
    this.crates = new Set();
    this.known = new Map();
  }
  peek = () => this.s[this.i];
  next() {
    if (this.i >= this.s.length) throw new Error("ends early");
    return this.s[this.i++];
  }
  eat(c) {
    if (this.s[this.i] !== c) return false;
    this.i++;
    return true;
  }
  base62() {
    let n = 0;
    if (this.eat("_")) return 0;
    for (let c; (c = this.next()) !== "_";) {
      const d = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ".indexOf(c);
      if (d < 0) throw new Error("bad number");
      n = n * 62 + d;
    }
    return n + 1;
  }
  disambiguator = () => this.eat("s") && this.base62();
  name() {
    this.eat("u"); // Punycode: shown as it is
    const digits = /^(0|[1-9][0-9]*)/.exec(this.s.slice(this.i, this.i + 9))?.[0];
    if (!digits) throw new Error("bad name");
    this.i += digits.length;
    this.eat("_");
    this.i += Number(digits);
    if (this.i > this.s.length) throw new Error("ends early");
    return this.s.slice(this.i - Number(digits), this.i);
  }
  /** What `B` points back to, read once with `read` (each place could be reached very many times). */
  back(read) {
    const at = this.base62();
    const key = `${read.name}${at}`;
    if (!this.known.has(key)) {
      if (at >= this.i) throw new Error("points forward");
      const here = this.i;
      this.i = at;
      this.known.set(key, read.call(this));
      this.i = here;
    }
    return this.known.get(key);
  }
  /** { crate, parts }: the crate it is defined in, then modules, type and function. */
  path() {
    switch (this.next()) {
      case "C": {
        this.disambiguator();
        const crate = this.name();
        this.crates.add(crate);
        return { crate, parts: [] };
      }
      case "M": {
        const at = this.implPath();
        return { crate: at.crate, parts: [...at.parts, `<${this.type()}>`] };
      }
      case "X": {
        const at = this.implPath();
        const type = this.type();
        return { crate: at.crate, parts: [...at.parts, `<${type} as ${last(this.path())}>`] };
      }
      case "Y": {
        const type = this.type();
        const trait = this.path();
        return { crate: trait.crate, parts: [...trait.parts, `<${type}>`] };
      }
      case "N": {
        const kind = this.next();
        const { crate, parts } = this.path();
        this.disambiguator();
        const name = this.name();
        const shown = kind === "C" ? "{closure}" : kind === "S" ? "{shim}" : name;
        return { crate, parts: shown ? [...parts, shown] : parts };
      }
      case "I": {
        const path = this.path();
        // Kept in case a parameter can't be read: the grammar doesn't cover every constant.
        this.generic ??= path;
        while (!this.eat("E")) {
          if (this.eat("L")) this.base62();
          else if (this.eat("K")) this.constant();
          else this.type();
        }
        return path;
      }
      case "B":
        return this.back(this.path);
      default:
        throw new Error("bad path");
    }
  }
  implPath() {
    this.disambiguator();
    return this.path();
  }
  /** Its short name: no modules, no parameters. */
  type() {
    const c = this.peek();
    if (BASIC[c]) return (this.i++, BASIC[c]);
    if (!"ASTRQPOFDWBw".includes(c)) return last(this.path());
    this.i++;
    switch (c) {
      case "A": {
        const type = this.type();
        this.constant();
        return `[${type}; _]`;
      }
      case "S":
        return `[${this.type()}]`;
      case "w":
      case "T": {
        const types = [];
        while (!this.eat("E")) types.push(this.type());
        return `(${types.join(", ")})`;
      }
      case "R":
      case "Q":
        if (this.eat("L")) this.base62();
        return `&${this.type()}`;
      case "P":
      case "O":
        return `*${this.type()}`;
      case "F":
        if (this.eat("G")) this.base62();
        this.eat("U");
        if (this.eat("K") && !this.eat("C")) this.name();
        while (!this.eat("E")) this.type();
        this.type();
        return "fn";
      case "D": {
        if (this.eat("G")) this.base62();
        const traits = [];
        while (!this.eat("E")) {
          traits.push(last(this.path()));
          while (this.eat("p")) {
            this.name();
            if (this.eat("K")) this.constant();
            else this.type();
          }
        }
        if (this.eat("L")) this.base62();
        return `dyn ${traits.join(" + ")}`;
      }
      case "B":
        return this.back(this.type);
      default:
        throw new Error("a type the grammar doesn't cover");
    }
  }
  constant() {
    if (this.eat("p")) return;
    if (this.eat("B")) return void this.back(this.constant);
    if (!BASIC[this.peek()]) throw new Error("a constant the grammar doesn't cover");
    this.i++;
    this.eat("n");
    while (!this.eat("_")) if (!/[0-9a-f]/.test(this.next())) throw new Error("bad constant");
  }
}

const last = (path) => path.parts.at(-1) ?? path.crate;

/**
 * A symbol as { crate, parts, crates }: "defined in" (crate, then modules, type and function) and every
 * crate named in it, with those of its type parameters. Null when it isn't Rust's or can't be read.
 */
export function readSymbol(symbol) {
  if (!symbol.startsWith("_R")) return null;
  const p = new Parser(symbol.slice(2));
  try {
    return { ...p.path(), crates: [...p.crates] };
  } catch {
    return p.generic ? { ...p.generic, crates: [...p.crates] } : null;
  }
}
