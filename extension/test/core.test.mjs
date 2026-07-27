// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { test } from 'node:test';
import assert from 'node:assert';
import { load, STUB_ADAPTER } from './helpers.mjs';

test('readState reports not-in-call when the mute control is absent', () => {
  const w = load(STUB_ADAPTER, '');
  assert.deepEqual(w.readState(w.document), { inCall: false, muted: false });
});

test('readState reports in-call and delegates muted-ness to the adapter', () => {
  const w = load(STUB_ADAPTER, '<button id="stub-mic" data-muted="true"></button>');
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: true });

  const w2 = load(STUB_ADAPTER, '<button id="stub-mic" data-muted="false"></button>');
  assert.deepEqual(w2.readState(w2.document), { inCall: true, muted: false });
});

test('requestToggle clicks the control the adapter selected', () => {
  const w = load(STUB_ADAPTER, '<button id="stub-mic" data-muted="false"></button>');
  let clicks = 0;
  w.document.querySelector('#stub-mic').addEventListener('click', () => { clicks++; });
  w.requestToggle(w.document);
  assert.strictEqual(clicks, 1);
});

test('requestToggle is a no-op when the control is absent', () => {
  const w = load(STUB_ADAPTER, '');
  assert.doesNotThrow(() => w.requestToggle(w.document));
});

test('the adapter supplies the APP label', () => {
  const w = load(STUB_ADAPTER, '');
  assert.strictEqual(w.APP, 'stub');
});

test('wirePageHide reports leaving the call when the page goes away', () => {
  const w = load(STUB_ADAPTER, '<button id="stub-mic" data-muted="false"></button>');
  const states = [];
  w.wirePageHide(w, (s) => states.push(s));

  w.dispatchEvent(new w.Event('pagehide'));

  assert.deepEqual(states, [{ inCall: false, muted: false }]);
});

test('wirePageShow re-announces the true state after a bfcache restore', () => {
  const w = load(STUB_ADAPTER, '<button id="stub-mic" data-muted="true"></button>');
  const states = [];
  w.wirePageShow(w, w.document, (s) => states.push(s));

  const restore = new w.Event('pageshow');
  Object.defineProperty(restore, 'persisted', { value: true });
  w.dispatchEvent(restore);

  assert.deepEqual(states, [{ inCall: true, muted: true }],
    'a restored page must re-announce that it is still in a call');
});

test('wirePageShow ignores an ordinary (non-persisted) pageshow', () => {
  const w = load(STUB_ADAPTER, '<button id="stub-mic" data-muted="true"></button>');
  const states = [];
  w.wirePageShow(w, w.document, (s) => states.push(s));

  w.dispatchEvent(new w.Event('pageshow')); // persisted is falsy on a normal load

  assert.deepStrictEqual(states, [],
    'a normal load is already covered by wireObserver connect-time reconciliation');
});
