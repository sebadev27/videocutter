import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { formatTime, parseTime } from "../src/time.ts";

describe("parseTime", () => {
  it("parsea segundos enteros y decimales", () => {
    assert.equal(parseTime("0"), 0);
    assert.equal(parseTime("30"), 30_000);
    assert.equal(parseTime("12.5"), 12_500);
    assert.equal(parseTime("5.125"), 5_125);
  });

  it("parsea MM:SS y MM:SS.mmm", () => {
    assert.equal(parseTime("01:30"), 90_000);
    assert.equal(parseTime("02:05.250"), 125_250);
    assert.equal(parseTime("10:00.000"), 600_000);
  });

  it("parsea HH:MM:SS y HH:MM:SS.mmm", () => {
    assert.equal(parseTime("1:02:03"), 3_723_000);
    assert.equal(parseTime("02:15:30.5"), 8_130_500);
  });

  it("rechaza cadenas vacias, texto invalido y valores fuera de rango", () => {
    assert.equal(parseTime(""), null);
    assert.equal(parseTime("   "), null);
    assert.equal(parseTime("abc"), null);
    assert.equal(parseTime("1:xx"), null);
    assert.equal(parseTime("-5"), null);
    assert.equal(parseTime("1:60"), null);
    assert.equal(parseTime("1:60:00"), null);
    assert.equal(parseTime("1::2"), null);
    assert.equal(parseTime("1:2:3:4"), null);
  });
});

describe("formatTime", () => {
  it("formatea minutos, segundos y milisegundos", () => {
    assert.equal(formatTime(0), "00:00.000");
    assert.equal(formatTime(90_500), "01:30.500");
    assert.equal(formatTime(3_723_045), "1:02:03.045");
  });

  it("maneja negativos, NaN y decimales", () => {
    assert.equal(formatTime(-100), "00:00.000");
    assert.equal(formatTime(Number.NaN), "00:00.000");
    assert.equal(formatTime(1500.6), "00:01.501");
  });
});
