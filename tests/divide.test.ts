import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  computePartCount,
  estimateSegmentBytes,
  findNearestKeyframes,
  formatBytes,
  splitDurationIntoSegments,
} from "../src/divide.ts";

describe("formatBytes", () => {
  it("formatea unidades legibles", () => {
    assert.equal(formatBytes(0), "0 KB");
    assert.equal(formatBytes(-50), "0 KB");
    assert.equal(formatBytes(512), "512 B");
    assert.equal(formatBytes(1024), "1.0 KB");
    assert.equal(formatBytes(150 * 1024), "150 KB");
    assert.equal(formatBytes(2.5 * 1024 * 1024), "2.5 MB");
    assert.equal(formatBytes(1.5 * 1024 * 1024 * 1024), "1.5 GB");
  });
});

describe("estimateSegmentBytes", () => {
  it("estima proporcionalmente a la duracion", () => {
    assert.equal(estimateSegmentBytes(0, 5_000, 10_000, 1_000_000), 500_000);
    assert.equal(estimateSegmentBytes(2_000, 7_000, 10_000, 2_000_000), 1_000_000);
    assert.equal(estimateSegmentBytes(0, 1_000, 0, 1_000_000), undefined);
  });
});

describe("computePartCount", () => {
  it("calcula partes en modo count", () => {
    assert.equal(computePartCount("count", 4, 100), 4);
    assert.equal(computePartCount("count", 3.9, 100), 3);
    assert.equal(computePartCount("count", 0, 100), 1);
    assert.equal(computePartCount("count", Number.NaN, 100), 1);
  });

  it("calcula partes en modo size (MB)", () => {
    const mb = 1024 * 1024;
    assert.equal(computePartCount("size", 500, 1_200 * mb), 3);
    assert.equal(computePartCount("size", 700, 500 * mb), 1);
    assert.equal(computePartCount("size", 0, 500 * mb), 1);
  });
});

describe("splitDurationIntoSegments", () => {
  it("cubre [0, total] sin huecos y con etiquetas parte 1..N", () => {
    const segs = splitDurationIntoSegments(10_000, 4);
    assert.equal(segs.length, 4);
    assert.equal(segs[0].start_ms, 0);
    assert.equal(segs[0].end_ms, 2_500);
    assert.equal(segs[0].label, "parte 1");
    assert.equal(segs[3].start_ms, 7_500);
    assert.equal(segs[3].end_ms, 10_000);
    assert.equal(segs[3].label, "parte 4");
  });

  it("omite segmentos de 0ms cuando n excede la duracion", () => {
    const segs = splitDurationIntoSegments(2, 5);
    assert.ok(segs.every((s) => s.end_ms > s.start_ms));
    assert.equal(segs.at(-1)?.end_ms, 2);
  });
});

describe("findNearestKeyframes", () => {
  const kfs = [0, 2_000, 4_000, 6_000, 8_000];

  it("encuentra los keyframes envolventes", () => {
    assert.deepEqual(findNearestKeyframes(kfs, 2_500, 5_100, 10_000), {
      beforeStart: 2_000,
      afterEnd: 6_000,
    });
  });

  it("respeta coincidencia exacta con keyframes", () => {
    assert.deepEqual(findNearestKeyframes(kfs, 2_000, 6_000, 10_000), {
      beforeStart: 2_000,
      afterEnd: 6_000,
    });
  });

  it("usa durationMs si endMs supera el ultimo keyframe", () => {
    assert.deepEqual(findNearestKeyframes(kfs, 7_000, 9_500, 10_000), {
      beforeStart: 6_000,
      afterEnd: 10_000,
    });
  });

  it("devuelve null sin keyframes", () => {
    assert.equal(findNearestKeyframes([], 1_000, 2_000, 5_000), null);
  });
});
