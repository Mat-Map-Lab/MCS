// Draws the frames Rust receives (RTSP, UDP, MJPEG) on a canvas: decoded by WebCodecs (the PC's hardware
// decoder where it has one), or as JPEG pictures. Each is drawn as soon as it is decoded: a pilot
// needs the newest picture, not an even pace.
import { t } from "@lingui/core/macro";
import type { VideoConfig, VideoEnd } from "../../core/types";
import type { VideoRecord } from "./records";

type Frame = Extract<VideoRecord, { kind: "frame" }>;

/** Frames waiting in the decoder at most: more, and it can't keep up. */
const MAX_WAITING = 20;
/** Decoder errors in a row (a frame lost on the way can cause one) before giving up. */
const MAX_ERRORS = 5;

const codecName = (codec: string) => (/^(hvc1|hev1)/.test(codec) ? "H.265" : /^avc/.test(codec) ? "H.264" : codec);

export class FramePlayer {
  private config: VideoDecoderConfig | "jpeg" | null = null;
  private decoder: VideoDecoder | null = null;
  private needKey = true;
  private errors = 0;
  private closed = false;

  constructor(
    private canvas: HTMLCanvasElement,
    private onDrawn: () => void,
    private onEnd: (end: VideoEnd) => void,
  ) {}

  async configure(c: VideoConfig) {
    this.closeDecoder();
    this.needKey = true;
    if (c.codec === "jpeg") {
      this.config = "jpeg";
      return;
    }
    const config: VideoDecoderConfig = { codec: c.codec, optimizeForLatency: true };
    // Without one, each key frame brings its own setup (Annex B).
    if (c.description.length) config.description = new Uint8Array(c.description);
    const supported = typeof VideoDecoder !== "undefined" && (await VideoDecoder.isConfigSupported(config).catch(() => null))?.supported;
    if (this.closed) return;
    if (!supported) {
      const codec = codecName(c.codec);
      this.onEnd({ reason: "unsupported", message: t`This computer can't decode ${codec} video. Set the camera to H.264 if it can send that.` });
      return;
    }
    this.config = config;
  }

  async frame(f: Frame) {
    if (this.closed || !this.config) return;
    if (this.config === "jpeg") {
      // One broken picture is skipped: the next comes right after it.
      const picture = await createImageBitmap(new Blob([f.data], { type: "image/jpeg" })).catch(() => null);
      if (!picture) return;
      if (!this.closed) this.draw(picture, picture.width, picture.height);
      picture.close();
      return;
    }
    if (this.decoder && this.decoder.decodeQueueSize > MAX_WAITING) this.restart();
    if (this.needKey && !f.key) return;
    this.needKey = false;
    this.decoder ??= this.open(this.config);
    try {
      this.decoder.decode(new EncodedVideoChunk({ type: f.key ? "key" : "delta", timestamp: f.timeUs, data: f.data }));
    } catch (e) {
      this.failed(e);
    }
  }

  close() {
    this.closed = true;
    this.closeDecoder();
  }

  private open(config: VideoDecoderConfig): VideoDecoder {
    const decoder: VideoDecoder = new VideoDecoder({
      output: (frame) => {
        if (decoder === this.decoder) {
          this.errors = 0;
          this.draw(frame, frame.displayWidth, frame.displayHeight);
        }
        frame.close();
      },
      error: (e) => {
        if (decoder === this.decoder) this.failed(e);
      },
    });
    decoder.configure(config);
    return decoder;
  }

  private failed(e: unknown) {
    this.restart();
    if (++this.errors < MAX_ERRORS || this.closed) return;
    console.error("video decoder failed", e);
    this.onEnd({ reason: "lost", message: t`The video can't be decoded.` });
  }

  /** Go on with a new decoder from the next key frame. */
  private restart() {
    this.closeDecoder();
    this.needKey = true;
  }

  private closeDecoder() {
    const d = this.decoder;
    this.decoder = null;
    if (d && d.state !== "closed") d.close();
  }

  private draw(picture: CanvasImageSource, width: number, height: number) {
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
    }
    this.canvas.getContext("2d")?.drawImage(picture, 0, 0, width, height);
    this.onDrawn();
  }
}
