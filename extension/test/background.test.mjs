// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { test } from 'node:test';
import assert from 'node:assert';
import { makeRelay } from '../src/background.js';

const NATIVE_HOST = 'io.github.rcorvus.muteme_linux_sync';

function makePort(t) {
  const listeners = { message: [], disconnect: [] };
  return {
    postMessage: t.mock.fn(),
    onMessage: { addListener: (fn) => listeners.message.push(fn) },
    onDisconnect: { addListener: (fn) => listeners.disconnect.push(fn) },
    _listeners: listeners,
  };
}

// A FRESH port per connect — critical. If connectNative kept handing back the
// same object, a relay that published to a stale port after reconnecting would
// still pass every test here.
function setup(t) {
  const ports = [];
  const connectNative = t.mock.fn(() => { const p = makePort(t); ports.push(p); return p; });
  const sendToContent = t.mock.fn();
  const relay = makeRelay({ connectNative, sendToContent });
  // Messages across all ports, in chronological order (ports are sequential).
  const sent = () => ports.flatMap((p) => p.postMessage.mock.calls.map((c) => c.arguments[0]));
  return { ports, connectNative, sendToContent, relay, sent };
}

test('connects to the native host on construction', (t) => {
  const { connectNative } = setup(t);
  assert.strictEqual(connectNative.mock.calls[0].arguments[0], NATIVE_HOST);
});

test('forwards the owner tab state, carrying its app label', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  assert.deepEqual(sent(), [{ type: 'state', inCall: true, muted: false, app: 'zoom' }]);
});

test('de-dupes an unchanged aggregate', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  assert.strictEqual(sent().length, 1, 'repeat states must not be re-sent');
});

test('an idle non-owner tab cannot disturb a live call', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  // The Teams PWA sits open all day emitting inCall:false.
  relay.onContentState(2, { inCall: false, muted: false, app: 'teams' });
  relay.onContentState(2, { inCall: false, muted: false, app: 'teams' });
  assert.deepEqual(sent(), [{ type: 'state', inCall: true, muted: false, app: 'zoom' }]);
});

test('ownership is sticky — a second tab joining a call cannot steal it', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' });
  assert.deepEqual(sent(), [{ type: 'state', inCall: true, muted: false, app: 'zoom' }]);
});

test('the owner muting itself does propagate', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: true, muted: true, app: 'zoom' });
  assert.deepEqual(sent()[1], { type: 'state', inCall: true, muted: true, app: 'zoom' });
});

test('when the owner leaves its call, an already-in-call tab is elected', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' });  // waits its turn
  relay.onContentState(1, { inCall: false, muted: false, app: 'zoom' }); // owner leaves
  assert.deepEqual(sent().at(-1), { type: 'state', inCall: true, muted: true, app: 'teams' });
});

test('with no tab in a call the daemon is told inCall:false', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: false, muted: false, app: 'zoom' });
  assert.deepEqual(sent().at(-1), { type: 'state', inCall: false, muted: false });
});

test('closing the owner tab re-elects another in-call tab', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' });
  relay.onTabRemoved(1);
  assert.deepEqual(sent().at(-1), { type: 'state', inCall: true, muted: true, app: 'teams' });
});

test('closing the only in-call tab reports inCall:false', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onTabRemoved(1);
  assert.deepEqual(sent().at(-1), { type: 'state', inCall: false, muted: false });
});

test('a toggle from the daemon is routed to the OWNER tab, not the last speaker', (t) => {
  const { relay, ports, sendToContent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: false, muted: false, app: 'teams' }); // last speaker
  ports[0]._listeners.message[0]({ type: 'toggle' });

  assert.strictEqual(sendToContent.mock.callCount(), 1);
  assert.strictEqual(sendToContent.mock.calls[0].arguments[0], 1, 'must target the owner');
  assert.strictEqual(sendToContent.mock.calls[0].arguments[1], 0, 'frameId');
  assert.deepEqual(sendToContent.mock.calls[0].arguments[2], { type: 'toggle' });
});

test('a toggle is dropped when no tab owns the button', (t) => {
  const { relay, ports, sendToContent } = setup(t);
  relay.onContentState(1, { inCall: false, muted: false, app: 'teams' });
  ports[0]._listeners.message[0]({ type: 'toggle' });
  assert.strictEqual(sendToContent.mock.callCount(), 0);
});

test('reconnects to the native host after onDisconnect fires', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { ports, connectNative } = setup(t);
  assert.strictEqual(connectNative.mock.callCount(), 1);

  ports[0]._listeners.disconnect[0]();
  t.mock.timers.tick(1000);

  assert.strictEqual(connectNative.mock.callCount(), 2);
});

test('reconnecting re-announces the live call, because the daemon forgot it', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { relay, ports } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });

  ports[0]._listeners.disconnect[0]();
  t.mock.timers.tick(1000);

  assert.strictEqual(ports.length, 2, 'a new port must be created');
  assert.deepStrictEqual(
    ports[1].postMessage.mock.calls[0].arguments[0],
    { type: 'state', inCall: true, muted: false, app: 'zoom', resync: true },
    'the live call must be re-announced on the NEW port'
  );
});

test('a reconnect re-announce is marked as a resync', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { relay, ports } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });

  ports[0]._listeners.disconnect[0]();
  t.mock.timers.tick(1000);

  assert.deepStrictEqual(ports[1].postMessage.mock.calls[0].arguments[0],
    { type: 'state', inCall: true, muted: false, app: 'zoom', resync: true });
});

test('the resync flag does not defeat de-duping of the next identical state', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { relay, ports } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  ports[0]._listeners.disconnect[0]();
  t.mock.timers.tick(1000);
  const after = ports[1].postMessage.mock.callCount();

  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });

  assert.strictEqual(ports[1].postMessage.mock.callCount(), after,
    'the same state must not re-send just because the resync flag differed');
});

test('ordinary state messages carry no resync flag', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  assert.strictEqual('resync' in sent()[0], false);
});

test('a state whose send threw is retried, not recorded as delivered', (t) => {
  const { relay, ports } = setup(t);
  ports[0].postMessage.mock.mockImplementationOnce(() => { throw new Error('disconnected port'); });

  assert.doesNotThrow(() => relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }));

  // Same state again: it must be attempted again, because the first never landed.
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  assert.strictEqual(ports[0].postMessage.mock.callCount(), 2,
    'the failed send must be re-attempted, not recorded as delivered');
  assert.deepStrictEqual(
    ports[0].postMessage.mock.calls.at(-1).arguments[0],
    { type: 'state', inCall: true, muted: false, app: 'zoom' }
  );
});

test('toggles keep reaching the owner while another tab is also in a call', (t) => {
  const { relay, ports, sendToContent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' });

  ports[0]._listeners.message[0]({ type: 'toggle' });

  assert.strictEqual(sendToContent.mock.calls[0].arguments[0], 1, 'owner, not the newer call');
});

test('a toggle rejected by a vanished owner releases the button and re-elects', async (t) => {
  const { relay, ports, sendToContent, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' });
  sendToContent.mock.mockImplementationOnce(
    () => Promise.reject(new Error('Receiving end does not exist')));

  ports[0]._listeners.message[0]({ type: 'toggle' });
  await new Promise((r) => setTimeout(r, 0));

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: true, app: 'teams' });
});

test('tab id 0 can own the button', (t) => {
  const { relay, ports, sendToContent, sent } = setup(t);
  relay.onContentState(0, { inCall: true, muted: false, app: 'zoom' });

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: false, app: 'zoom' });
  ports[0]._listeners.message[0]({ type: 'toggle' });
  assert.strictEqual(sendToContent.mock.calls[0].arguments[0], 0);
});

test('removing a non-owner tab does not disturb the owner', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(2, { inCall: false, muted: false, app: 'teams' });
  const before = sent().length;

  relay.onTabRemoved(2);

  assert.strictEqual(sent().length, before, 'nothing new should be published');
});

test('de-duping does not wedge the relay permanently mute', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: true, muted: true, app: 'zoom' });

  assert.strictEqual(sent().length, 2, 'the real change after a duplicate must still send');
});

test('a stale rejection does not drop a tab that has since re-registered', async (t) => {
  const { relay, ports, sendToContent, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  let rejectIt;
  sendToContent.mock.mockImplementationOnce(
    () => new Promise((_, rej) => { rejectIt = rej; }));

  ports[0]._listeners.message[0]({ type: 'toggle' });
  // The tab reloads and its new content script re-registers BEFORE the old
  // send's rejection lands.
  relay.onContentState(1, { inCall: true, muted: true, app: 'zoom' });
  rejectIt(new Error('Receiving end does not exist'));
  await new Promise((r) => setTimeout(r, 0));

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: true, app: 'zoom' },
    'the re-registered tab must keep the button');
});

test('a rejection that is not "receiver gone" must not drop a healthy owner', async (t) => {
  const { relay, ports, sendToContent, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' });
  sendToContent.mock.mockImplementationOnce(
    () => Promise.reject(new Error('message port closed before a response was received')));

  ports[0]._listeners.message[0]({ type: 'toggle' });
  await new Promise((r) => setTimeout(r, 0));

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: false, app: 'zoom' },
    'a healthy owner must survive an unrelated rejection');
});

test('tab id 0 keeps the button stickily against a later call', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(0, { inCall: true, muted: false, app: 'zoom' });
  relay.onContentState(1, { inCall: true, muted: true, app: 'teams' });

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: false, app: 'zoom' },
    'tab 0 must not lose the button to a later call');
});

test('a shell frame reporting no call cannot clobber the meeting frame in the same tab', (t) => {
  const { relay, sent } = setup(t);
  // Zoom: frame 0 is the PWA shell (no mute control), frame 7 is #webclient.
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }, 7);
  relay.onContentState(1, { inCall: false, muted: false, app: 'zoom' }, 0);
  relay.onContentState(1, { inCall: false, muted: false, app: 'zoom' }, 0);

  assert.deepStrictEqual(sent(), [{ type: 'state', inCall: true, muted: false, app: 'zoom' }]);
});

test('toggles are routed to the owning FRAME, not just the tab', (t) => {
  const { relay, ports, sendToContent } = setup(t);
  relay.onContentState(1, { inCall: false, muted: false, app: 'zoom' }, 0);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }, 7);

  ports[0]._listeners.message[0]({ type: 'toggle' });

  assert.strictEqual(sendToContent.mock.calls[0].arguments[0], 1, 'tabId');
  assert.strictEqual(sendToContent.mock.calls[0].arguments[1], 7, 'frameId');
  assert.deepStrictEqual(sendToContent.mock.calls[0].arguments[2], { type: 'toggle' });
});

test('closing a tab drops every one of its frames', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }, 7);
  relay.onContentState(1, { inCall: false, muted: false, app: 'zoom' }, 0);
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' }, 0);

  relay.onTabRemoved(1);

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: true, app: 'teams' });
});

test('the same frameId in different tabs are distinct owners', (t) => {
  const { relay, sent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }, 0);
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' }, 0);
  relay.onTabRemoved(1);

  assert.deepStrictEqual(sent().at(-1), { type: 'state', inCall: true, muted: true, app: 'teams' });
});

test('a press is re-delivered to the new owner, not swallowed, when the owner is dead', async (t) => {
  const { relay, ports, sendToContent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }, 7);
  relay.onContentState(2, { inCall: true, muted: true, app: 'teams' }, 0);
  sendToContent.mock.mockImplementationOnce(
    () => Promise.reject(new Error('Frame with ID 7 was removed')));

  ports[0]._listeners.message[0]({ type: 'toggle' });
  await new Promise((r) => setTimeout(r, 0));

  assert.strictEqual(sendToContent.mock.callCount(), 2, 'the press must be retried');
  const retry = sendToContent.mock.calls[1].arguments;
  assert.strictEqual(retry[0], 2, 'retried to the newly elected tab');
  assert.strictEqual(retry[1], 0, 'retried to the newly elected frame');
  assert.deepStrictEqual(retry[2], { type: 'toggle' });
});

test('a press against a dead owner with no successor stops cleanly', async (t) => {
  const { relay, ports, sendToContent } = setup(t);
  relay.onContentState(1, { inCall: true, muted: false, app: 'zoom' }, 7);
  sendToContent.mock.mockImplementation(
    () => Promise.reject(new Error('Frame with ID 7 was removed')));

  ports[0]._listeners.message[0]({ type: 'toggle' });
  await new Promise((r) => setTimeout(r, 0));

  assert.strictEqual(sendToContent.mock.callCount(), 1, 'must not loop');
});
