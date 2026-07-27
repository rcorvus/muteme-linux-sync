// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { test } from 'node:test';
import assert from 'node:assert';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

const PINNED_ID = 'ijjjemgnacaohacdiopfjapjpbojaaoo';

const manifest = JSON.parse(
  readFileSync(new URL('../manifest.json', import.meta.url), 'utf8'));

test('manifest pins the extension identity with a key', () => {
  assert.ok(manifest.key, 'manifest.json must carry a `key` field');
});

test('the committed key derives the pinned extension id', () => {
  // Chrome: sha256(DER public key) -> first 16 bytes -> hex -> map 0-f to a-p.
  const der = Buffer.from(manifest.key, 'base64');
  const hex = createHash('sha256').update(der).digest('hex').slice(0, 32);
  const id = [...hex].map((c) => String.fromCharCode(97 + parseInt(c, 16))).join('');
  assert.strictEqual(id, PINNED_ID);
});

test('the native-messaging host manifest allows exactly that id', () => {
  const nmh = JSON.parse(readFileSync(
    new URL('../../dist/io.github.rcorvus.muteme_linux_sync.json', import.meta.url), 'utf8'));
  assert.deepStrictEqual(nmh.allowed_origins, [`chrome-extension://${PINNED_ID}/`]);
});
