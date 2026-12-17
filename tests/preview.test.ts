import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  clampTimeMs,
  findNextKeyframe,
  findPrevKeyframe,
  frameStepMs,
  hasRealVideoStream,
  sampleKeyframeTicks,
  shouldPreferFrameMode,
} from "../src/preview.ts";
import type { VideoInfo } from "../src/types.ts";

function sampleVideo(overrides: Partial<VideoInfo> = {}): VideoInfo {
  return {
    path: "C:/videos/demo.mp4",
    duration_ms: 10_000,
    container: "mp4",
    size_bytes: 5_000_000,
    streams: [{ index: 0, codec_type: "video", codec_name: "h264", language: null }],
    keyframes_ms: [0, 2000, 4000, 6000, 8000],
    fps: 30,
    ...overrides,
  };
}

describe("shouldPreferFrameMode", () => {
  it("usa reproductor nativo para MP4/WebM/MKV H.264", () => {
    assert.equal(shouldPreferFrameMode(sampleVideo()), false);
    assert.equal(
      shouldPreferFrameMode(sampleVideo({ path: "clip.mkv", container: "matroska" })),
      false
    );
  });

  it("va directo a modo fotogramas en TS, AVI y códecs no nativos", () => {
    assert.equal(
      shouldPreferFrameMode(sampleVideo({ path: "grabacion.ts", container: "mpegts" })),
      true
    );
    assert.equal(
      shouldPreferFrameMode(sampleVideo({ path: "antiguo.avi", container: "avi" })),
      true
    );
    assert.equal(
      shouldPreferFrameMode(
        sampleVideo({
          streams: [{ index: 0, codec_type: "video", codec_name: "prores", language: null }],
        })
      ),
      true
    );
  });
});

describe("hasRealVideoStream", () => {
  it("ignora carátulas attached_pic", () => {
    const audioWithCover = sampleVideo({
      streams: [
        { index: 0, codec_type: "audio", codec_name: "aac", language: null },
        { index: 1, codec_type: "video", codec_name: "mjpeg", language: null, attached_pic: true },
      ],
    });
    assert.equal(hasRealVideoStream(audioWithCover), false);
    assert.equal(hasRealVideoStream(sampleVideo()), true);
  });
});

describe("frameStepMs y clampTimeMs", () => {
  it("calcula el paso de 1 fotograma según FPS con fallback seguro", () => {
    assert.equal(frameStepMs(24), 42);
    assert.equal(frameStepMs(30), 33);
    assert.equal(frameStepMs(60), 17);
    assert.equal(frameStepMs(null), 33);
    assert.equal(frameStepMs(0), 33);
  });

  it("acota tiempos a [0, durationMs]", () => {
    assert.equal(clampTimeMs(-50, 1000), 0);
    assert.equal(clampTimeMs(500.4, 1000), 500);
    assert.equal(clampTimeMs(5000, 1000), 1000);
  });
});

describe("findPrevKeyframe y findNextKeyframe", () => {
  const kfs = [0, 2000, 4000, 6000, 8000];

  it("salta al keyframe anterior evitando atascarse si ya está sobre uno", () => {
    assert.equal(findPrevKeyframe(kfs, 4000), 2000);
    assert.equal(findPrevKeyframe(kfs, 4010), 2000);
    assert.equal(findPrevKeyframe(kfs, 4500), 4000);
    assert.equal(findPrevKeyframe(kfs, 10), 0);
  });

  it("salta al keyframe siguiente o al final del video", () => {
    assert.equal(findNextKeyframe(kfs, 2000, 10_000), 4000);
    assert.equal(findNextKeyframe(kfs, 2010, 10_000), 4000);
    assert.equal(findNextKeyframe(kfs, 8000, 10_000), 10_000);
  });
});

describe("sampleKeyframeTicks", () => {
  it("devuelve posiciones porcentuales y limita la cantidad máxima", () => {
    assert.deepEqual(sampleKeyframeTicks([0, 2500, 5000, 10_000], 10_000, 10), [0, 25, 50, 100]);
    const many = Array.from({ length: 500 }, (_, i) => i * 100);
    const sampled = sampleKeyframeTicks(many, 50_000, 50);
    assert.equal(sampled.length, 50);
  });
});
