// Test-only setup (CLEAN-16): jsdom 25 has no `PointerEvent`, so `fireEvent.pointerDown(el, { button: 2 })` would
// build a plain `Event` that drops `button`/`pointerType`. Real browsers (Chrome, WebView2, WebKitGTK) always have
// it. This minimal subclass of `MouseEvent` carries the init fields the radio-activation tests assert on.

if (typeof globalThis.PointerEvent === 'undefined') {
  class PointerEventPolyfill extends MouseEvent {
    readonly pointerId: number;
    readonly pointerType: string;
    readonly isPrimary: boolean;

    constructor(type: string, init: PointerEventInit = {}) {
      super(type, init);
      this.pointerId = init.pointerId ?? 1;
      this.pointerType = init.pointerType ?? 'mouse';
      this.isPrimary = init.isPrimary ?? true;
    }
  }
  Object.defineProperty(globalThis, 'PointerEvent', {
    value: PointerEventPolyfill,
    configurable: true,
    writable: true,
  });
}
