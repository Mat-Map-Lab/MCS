// hls.js's requests, made by Rust (`video_fetch`): the UI never reaches outside by itself.
import type { Loader, LoaderCallbacks, LoaderConfiguration, LoaderContext, LoaderStats } from "hls.js";
import { api } from "../../core/api";
import type { VideoFetchHead } from "../../core/types";

const noStats = (): LoaderStats => ({
  aborted: false,
  loaded: 0,
  retry: 0,
  total: 0,
  chunkCount: 0,
  bwEstimate: 0,
  loading: { start: 0, first: 0, end: 0 },
  parsing: { start: 0, end: 0 },
  buffering: { start: 0, first: 0, end: 0 },
});

/** An answer of `video_fetch`: the head's length (u32, little-endian), the head, the bytes. */
export function readFetched(answer: ArrayBuffer): VideoFetchHead & { data: ArrayBuffer } {
  const length = new DataView(answer).getUint32(0, true);
  const head: VideoFetchHead = JSON.parse(new TextDecoder().decode(new Uint8Array(answer, 4, length)));
  return { ...head, data: answer.slice(4 + length) };
}

/** The loader class for one stream (`video_open`'s number). */
export function hlsLoaderFor(stream: number) {
  return class implements Loader<LoaderContext> {
    context: LoaderContext | null = null;
    stats = noStats();
    private callbacks: LoaderCallbacks<LoaderContext> | null = null;
    private timer = 0;

    load(context: LoaderContext, config: LoaderConfiguration, callbacks: LoaderCallbacks<LoaderContext>) {
      this.context = context;
      this.callbacks = callbacks;
      const stats = this.stats;
      stats.loading.start = performance.now();
      this.timer = window.setTimeout(() => {
        const c = this.finish();
        c?.onTimeout(stats, context, null);
      }, config.loadPolicy.maxLoadTimeMs);
      // hls.js's end of a range is the first byte after it; an end of 0 is no range.
      const part = context.rangeEnd ? { first: context.rangeStart ?? 0, last: context.rangeEnd - 1 } : null;
      api.videoFetch(stream, context.url, part).then(
        (answer) => {
          const c = this.finish();
          if (!c) return;
          const { url, firstMs, data } = readFetched(answer);
          const now = performance.now();
          stats.loading.first = Math.min(stats.loading.start + firstMs, now);
          stats.loading.end = now;
          stats.loaded = stats.total = data.byteLength;
          c.onSuccess({ url, data: context.responseType === "arraybuffer" ? data : new TextDecoder().decode(data) }, stats, context, null);
        },
        (e) => this.finish()?.onError({ code: 0, text: String(e) }, context, null, stats),
      );
    }

    /** The callbacks, once: an answer after an abort or a timeout is nobody's. */
    private finish() {
      window.clearTimeout(this.timer);
      const c = this.callbacks;
      this.callbacks = null;
      return c;
    }

    abort() {
      const c = this.finish();
      if (!c || !this.context) return;
      this.stats.aborted = true;
      c.onAbort?.(this.stats, this.context, null);
    }

    destroy() {
      this.finish();
      this.context = null;
    }
  };
}
