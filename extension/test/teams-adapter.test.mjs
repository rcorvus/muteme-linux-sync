// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { test } from 'node:test';
import assert from 'node:assert';
import { load, readAdapter } from './helpers.mjs';

// Fixtures mirror the real Teams mic button confirmed in the Task S spike:
// id="microphone-button", data-state mic/mic-off.
const TEAMS = readAdapter('teams');

test('teams: not-in-call when mic button absent', () => {
  const w = load(TEAMS, '');
  assert.deepEqual(w.readState(w.document), { inCall: false, muted: false });
});

test('teams: muted when data-state is mic-off', () => {
  const w = load(TEAMS, '<button id="microphone-button" data-state="mic-off" aria-label="Unmute mic"></button>');
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: true });
});

test('teams: live when data-state is mic', () => {
  const w = load(TEAMS, '<button id="microphone-button" data-state="mic" aria-label="Mute mic"></button>');
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: false });
});

test('teams: falls back to aria-label when data-state is absent', () => {
  const w = load(TEAMS, '<button id="microphone-button" aria-label="Unmute mic"></button>');
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: true });
});

test('teams: requestToggle clicks the mic button', () => {
  const w = load(TEAMS, '<button id="microphone-button" data-state="mic"></button>');
  let clicks = 0;
  w.document.querySelector('#microphone-button').addEventListener('click', () => { clicks++; });
  w.requestToggle(w.document);
  assert.strictEqual(clicks, 1);
});

test('teams: declares its APP label', () => {
  const w = load(TEAMS, '');
  assert.strictEqual(w.APP, 'teams');
});
