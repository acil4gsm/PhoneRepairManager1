import test from 'node:test';
import assert from 'node:assert/strict';
import { formatMinorUnits, parseMinorUnits } from '../src/features/inventory/money.ts';

test('parses decimal prices into exact minor units', () => {
  assert.equal(parseMinorUnits('12'), 1200);
  assert.equal(parseMinorUnits('12.3'), 1230);
  assert.equal(parseMinorUnits('12.34'), 1234);
  assert.equal(parseMinorUnits('0.05'), 5);
});

test('formats minor units without floating-point precision loss', () => {
  assert.equal(formatMinorUnits(5), '0.05');
  assert.equal(formatMinorUnits(12345), '123.45');
  assert.equal(formatMinorUnits(Number.MAX_SAFE_INTEGER), '90071992547409.91');
  assert.equal(parseMinorUnits(formatMinorUnits(Number.MAX_SAFE_INTEGER)), Number.MAX_SAFE_INTEGER);
});

test('rejects invalid, negative, over-precise and unsafe prices', () => {
  for (const value of ['', '-1', '1.234', '1e3', '90071992547409.92', '9'.repeat(10000)]) {
    assert.equal(parseMinorUnits(value), null, `expected rejection for ${value.slice(0, 32)}`);
  }
  assert.throws(() => formatMinorUnits(-1), RangeError);
  assert.throws(() => formatMinorUnits(Number.MAX_SAFE_INTEGER + 1), RangeError);
});
