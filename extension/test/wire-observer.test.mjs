// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { test } from 'node:test';
import assert from 'node:assert';
import { load, readAdapter, flushMicrotasks } from './helpers.mjs';

const TEAMS = readAdapter('teams');

test('wireObserver emits once on connect and de-dupes no-op mutations', async () => {
  const w = load(TEAMS, '<button id="microphone-button" data-state="mic" aria-label="Mute mic"></button>');
  const states = [];
  const obs = w.wireObserver(w.document, (s) => states.push(s));

  // Connect-time reconciliation is synchronous.
  assert.strictEqual(states.length, 1);
  assert.deepEqual(states[0], { inCall: true, muted: false });

  // A mutation that doesn't change the derived state must not re-emit.
  const btn = w.document.querySelector('#microphone-button');
  btn.setAttribute('aria-label', 'Mute mic');
  await flushMicrotasks();
  assert.strictEqual(states.length, 1, 'no-op mutation must not re-emit');

  // A mutation that does change the derived state must emit again.
  btn.setAttribute('data-state', 'mic-off');
  await flushMicrotasks();
  assert.strictEqual(states.length, 2, 'real state change must emit');
  assert.deepEqual(states[1], { inCall: true, muted: true });

  obs.disconnect();
});
