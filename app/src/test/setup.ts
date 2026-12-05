// jsdom lacks layout: give elements a size so the virtualised list renders rows.
class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
(globalThis as unknown as { ResizeObserver: typeof RO }).ResizeObserver ??= RO;
Element.prototype.getBoundingClientRect = function () {
  return { width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON() {} } as DOMRect;
};
for (const [k, v] of [['offsetHeight', 800], ['offsetWidth', 1200], ['clientHeight', 800], ['clientWidth', 1200]] as const) {
  Object.defineProperty(HTMLElement.prototype, k, { configurable: true, get: () => v });
}
window.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {} })) as unknown as typeof matchMedia;
Element.prototype.scrollIntoView ??= () => {};

import { cleanup } from '@testing-library/react';
import { afterEach } from 'vitest';
afterEach(cleanup);
