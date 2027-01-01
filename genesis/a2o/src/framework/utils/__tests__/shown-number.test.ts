import { strict as assert } from 'node:assert';
import { test } from 'node:test';

import { shownNumber } from '../shown-number.js';

void test('a shown figure is read with its thousands separators', () => {
  assert.equal(shownNumber('0'), 0);
  assert.equal(shownNumber('999'), 999);
  assert.equal(shownNumber('1,234'), 1234);
  assert.equal(shownNumber('12,345,678'), 12_345_678);
});

void test('what is not a figure is never read as one, least of all as 0', () => {
  for (const text of ['', '—', 'Not measured', '1,23', '12 people', '1.5']) {
    assert.equal(shownNumber(text), null, JSON.stringify(text));
  }
});
