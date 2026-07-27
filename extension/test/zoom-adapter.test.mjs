// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { test } from 'node:test';
import assert from 'node:assert';
import { load, readAdapter } from './helpers.mjs';

// Fixtures are the real markup captured from the live Zoom web client.
const ZOOM = readAdapter('zoom');

const MUTED = `<button type="button" class="footer-button-base__button ax-outline join-audio-container__btn"
  aria-label="unmute my microphone" aria-disabled="false"><div class="footer-button-base__img-layer">
  <svg width="24" height="24" viewBox="0 0 24 24" class="SvgAudioUnmute"></svg></div></button>`;

const LIVE = `<button type="button" class="footer-button-base__button ax-outline join-audio-container__btn"
  aria-label="mute my microphone" aria-disabled="false"><div class="footer-button-base__img-layer">
  <div class="audio-voip-active-icon"><svg width="24" height="24" viewBox="0 0 24 24"
  class="SvgAudioMute"></svg></div></div></button>`;

// The "More audio controls" chevron shares the .footer-button-base__button base class.
// Matching it instead of the mic would open a menu rather than toggle the mic.
const CHEVRON = `<button type="button" class="footer-button-base__button ax-outline footer-sub-toggle-base"
  bsrole="toggle" aria-label="More audio controls"><svg class="SvgChevron"></svg></button>`;

test('zoom: not-in-call when the mute control is absent', () => {
  const w = load(ZOOM, '');
  assert.deepEqual(w.readState(w.document), { inCall: false, muted: false });
});

test('zoom: reports muted from the SvgAudioUnmute icon', () => {
  const w = load(ZOOM, MUTED);
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: true });
});

test('zoom: reports live from the SvgAudioMute icon', () => {
  const w = load(ZOOM, LIVE);
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: false });
});

test('zoom: falls back to aria-label when the icon class is absent', () => {
  const w = load(ZOOM, `<button class="join-audio-container__btn"
    aria-label="Unmute my microphone"></button>`);
  assert.deepEqual(w.readState(w.document), { inCall: true, muted: true });
});

test('zoom: ignores the "More audio controls" chevron', () => {
  const w = load(ZOOM, CHEVRON);
  assert.deepEqual(w.readState(w.document), { inCall: false, muted: false });
});

test('zoom: requestToggle clicks the mic button, not the chevron', () => {
  const w = load(ZOOM, CHEVRON + LIVE);
  let mic = 0, chevron = 0;
  w.document.querySelector('.join-audio-container__btn')
    .addEventListener('click', () => { mic++; });
  w.document.querySelector('.footer-sub-toggle-base')
    .addEventListener('click', () => { chevron++; });
  w.requestToggle(w.document);
  assert.strictEqual(mic, 1);
  assert.strictEqual(chevron, 0);
});

test('zoom: declares its APP label', () => {
  const w = load(ZOOM, '');
  assert.strictEqual(w.APP, 'zoom');
});
