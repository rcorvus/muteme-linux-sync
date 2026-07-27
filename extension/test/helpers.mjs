// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { JSDOM } from 'jsdom';
import { readFileSync } from 'node:fs';

const CORE_JS = readFileSync(new URL('../src/core.js', import.meta.url), 'utf8');

/** Read a real shipped adapter's source, e.g. readAdapter('teams'). */
export function readAdapter(name) {
  return readFileSync(new URL(`../src/adapters/${name}.js`, import.meta.url), 'utf8');
}

/**
 * Load [adapter, core.js] into one jsdom window as two separate classic
 * scripts — exactly how Chrome injects them into a single isolated world.
 * No `chrome` global is defined, so core's runtime bridge is skipped.
 */
export function load(adapterSrc, bodyHtml = '') {
  const dom = new JSDOM(`<!DOCTYPE html><body>${bodyHtml}</body>`, { runScripts: 'dangerously' });
  for (const src of [adapterSrc, CORE_JS]) {
    const script = dom.window.document.createElement('script');
    script.textContent = src;
    dom.window.document.body.appendChild(script);
  }
  return dom.window;
}

/** A minimal adapter used to test core.js independently of any real app's DOM. */
export const STUB_ADAPTER = `
  var APP = 'stub';
  var CONTRACT = {
    muteButtonSelector: '#stub-mic',
    isMuted(el) { return el.getAttribute('data-muted') === 'true'; },
  };
`;

/** MutationObserver callbacks are microtasks in jsdom; yield before asserting. */
export function flushMicrotasks() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}
