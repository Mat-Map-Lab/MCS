// A download that survives a server's bad moment: tried again after 2, 8 and 30 s when there is no
// answer, or one that says "later" (408, 429, 5xx). Any other answer, such as 404, fails at once.
const WAITS_S = [2, 8, 30];

/** The bytes at `url`. */
export async function download(url, waits = WAITS_S) {
  for (let tried = 0; ; tried++) {
    let problem;
    try {
      const res = await fetch(url);
      if (res.ok) return Buffer.from(await res.arrayBuffer());
      problem = new Error(`${url}: HTTP ${res.status}`);
      if (![408, 429].includes(res.status) && res.status < 500) throw Object.assign(problem, { final: true });
    } catch (e) {
      if (e.final) throw e;
      problem ??= new Error(`${url}: ${e.cause?.message ?? e.message}`);
    }
    if (tried >= waits.length) throw problem;
    console.warn(`${problem.message}; again in ${waits[tried]} s`);
    await new Promise((r) => setTimeout(r, waits[tried] * 1000));
  }
}
