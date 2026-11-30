import { act, fireEvent, render, screen } from '@testing-library/react';
import React from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { Segmented } from './Segmented';
import {
  __setRadioGeometryAllowUntrustedForTests,
  installRadioGeometryFallback,
} from './radioGeometry';

const RADIO_RECT = new DOMRect(100, 100, 100, 40);
const ZERO_RECT = new DOMRect(0, 0, 0, 0);

const originalRect = Element.prototype.getBoundingClientRect;
type ElementsFromPoint = typeof document.elementsFromPoint;
let originalEfp: ElementsFromPoint | undefined;
let uninstall: () => void;

const OPTIONS = [
  { value: 'a', label: 'A' },
  { value: 'b', label: 'B' },
];

/** Radio `b` gets RADIO_RECT; `elementsFromPoint` answers with the given stack (top first). */
function stage(stack: () => Element[]): void {
  Element.prototype.getBoundingClientRect = function rect(this: Element): DOMRect {
    return this.getAttribute('data-testid') === 'radio-b' ? RADIO_RECT : ZERO_RECT;
  };
  document.elementsFromPoint = () => stack();
}

function Harness({
  onChange,
  disabled = false,
  overlayRole,
}: {
  onChange: (v: string) => void;
  disabled?: boolean;
  overlayRole?: string;
}): React.ReactElement {
  return (
    <div>
      <Segmented
        options={[OPTIONS[0], { ...OPTIONS[1], disabled }]}
        value="a"
        onChange={onChange}
      />
      <div data-testid="overlay" role={overlayRole} />
    </div>
  );
}

function radioB(): HTMLElement {
  const el = screen.getAllByRole('radio').find((r) => r.textContent === 'B');
  if (!el) throw new Error('radio B missing');
  el.setAttribute('data-testid', 'radio-b');
  return el;
}

function down(target: Element, init: PointerEventInit = {}): void {
  fireEvent.pointerDown(target, { button: 0, clientX: 150, clientY: 120, ...init });
}

describe('radioGeometry fallback (CLEAN-17)', () => {
  beforeEach(() => {
    originalEfp = document.elementsFromPoint;
    __setRadioGeometryAllowUntrustedForTests(true);
    uninstall = installRadioGeometryFallback();
  });

  afterEach(() => {
    uninstall();
    __setRadioGeometryAllowUntrustedForTests(false);
    Element.prototype.getBoundingClientRect = originalRect;
    if (originalEfp) document.elementsFromPoint = originalEfp;
    else Reflect.deleteProperty(document, 'elementsFromPoint');
  });

  it('activates a radio hidden under an overlay exactly once, and swallows the follow-up real click', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith('b');

    fireEvent.pointerUp(overlay, { button: 0 });
    fireEvent.click(radio, { detail: 1 });
    expect(onChange).toHaveBeenCalledTimes(1);
    fireEvent.click(overlay, { detail: 1 });
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it('a later gesture on the same radio works again', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay);
    down(overlay);
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it('does nothing when the target already is the radio (one activation, from radioActivation)', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const radio = radioB();
    stage(() => [radio]);

    down(radio);
    expect(onChange).toHaveBeenCalledTimes(1);
    fireEvent.click(radio, { detail: 1 });
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it('leaves a press on the radio label to radioActivation (one activation, none from the fallback)', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const radio = radioB();
    stage(() => [radio]);
    const label = radio.querySelector('span');
    if (!label) throw new Error('label span missing');

    down(label);
    expect(onChange).toHaveBeenCalledTimes(1);
    fireEvent.click(label, { detail: 1 });
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it('does not activate when a dialog legitimately covers the point', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} overlayRole="dialog" />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each(['menu', 'listbox', 'alertdialog'])('does not activate under role=%s', (role) => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} overlayRole={role} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('does not activate under a toast container or an explicit ignore marker', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    overlay.className = 'w-toast-container';
    down(overlay);
    overlay.className = '';
    overlay.setAttribute('data-radio-geometry', 'ignore');
    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('does not activate a radio that sits outside an open aria-modal', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    const modal = document.createElement('div');
    modal.setAttribute('aria-modal', 'true');
    document.body.appendChild(modal);
    stage(() => [overlay, radio]);

    try {
      down(overlay);
      expect(onChange).not.toHaveBeenCalled();
    } finally {
      modal.remove();
    }
  });

  it('ignores a disabled radio', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} disabled />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('ignores an aria-hidden / inert radio', () => {
    const onChange = vi.fn();
    const { container } = render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    container.setAttribute('aria-hidden', 'true');
    down(overlay);
    container.removeAttribute('aria-hidden');
    container.setAttribute('inert', '');
    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('ignores a radio with a zero-size rect or a point outside the rect', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay, { clientX: 500, clientY: 500 });
    expect(onChange).not.toHaveBeenCalled();

    Element.prototype.getBoundingClientRect = () => ZERO_RECT;
    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('ignores text inputs as the target', () => {
    const onChange = vi.fn();
    render(
      <div>
        <Harness onChange={onChange} />
        <input data-testid="field" />
      </div>
    );
    const radio = radioB();
    const field = screen.getByTestId('field');
    stage(() => [field, radio]);

    down(field);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('ignores untrusted events unless a test opts in', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    __setRadioGeometryAllowUntrustedForTests(false);
    down(overlay);
    expect(onChange).not.toHaveBeenCalled();

    __setRadioGeometryAllowUntrustedForTests(true);
    down(overlay);
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it('ignores the right and middle buttons', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay, { button: 2 });
    down(overlay, { button: 1 });
    expect(onChange).not.toHaveBeenCalled();
  });

  it('does nothing after cleanup', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    act(() => uninstall());
    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
    uninstall = installRadioGeometryFallback();
  });
});

describe('radioGeometry fallback — visibility and cover rules (CLEAN-19)', () => {
  function StickyHarness({ onChange }: { onChange: (v: string) => void }): React.ReactElement {
    return (
      <div>
        <header data-testid="toolbar" style={{ position: 'sticky', top: 0 }}>
          <button type="button" data-testid="inbox">
            Inbox
          </button>
          <div data-testid="toolbar-gap" />
        </header>
        <div data-testid="scroller" style={{ overflow: 'auto' }}>
          <Segmented options={OPTIONS} value="a" onChange={onChange} />
        </div>
        <div data-testid="overlay" />
      </div>
    );
  }

  beforeEach(() => {
    originalEfp = document.elementsFromPoint;
    __setRadioGeometryAllowUntrustedForTests(true);
    uninstall = installRadioGeometryFallback();
  });

  afterEach(() => {
    uninstall();
    __setRadioGeometryAllowUntrustedForTests(false);
    Element.prototype.getBoundingClientRect = originalRect;
    if (originalEfp) document.elementsFromPoint = originalEfp;
    else Reflect.deleteProperty(document, 'elementsFromPoint');
  });

  it('(a) does not activate a radio whose rect holds the point but that is not in the hit-test stack (scrolled away)', () => {
    const onChange = vi.fn();
    render(<StickyHarness onChange={onChange} />);
    radioB();
    const gap = screen.getByTestId('toolbar-gap');
    stage(() => [gap, screen.getByTestId('toolbar'), document.body]);

    down(gap);
    down(screen.getByTestId('overlay'));
    expect(onChange).not.toHaveBeenCalled();
  });

  it('(b) does not activate a radio under empty space of a position:sticky header', () => {
    const onChange = vi.fn();
    render(<StickyHarness onChange={onChange} />);
    const radio = radioB();
    const gap = screen.getByTestId('toolbar-gap');
    stage(() => [gap, screen.getByTestId('toolbar'), radio]);

    down(gap);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('(b2) does not activate under an element whose ancestor is position:fixed', () => {
    const onChange = vi.fn();
    render(
      <div>
        <div data-testid="fixed" style={{ position: 'fixed' }}>
          <span data-testid="fixed-child" />
        </div>
        <Segmented options={OPTIONS} value="a" onChange={onChange} />
      </div>
    );
    const radio = radioB();
    const child = screen.getByTestId('fixed-child');
    stage(() => [child, screen.getByTestId('fixed'), radio]);

    down(child);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('(c) does not activate when the click lands on a button inside the sticky header above a radio in the stack', () => {
    const onChange = vi.fn();
    render(<StickyHarness onChange={onChange} />);
    const radio = radioB();
    const inbox = screen.getByTestId('inbox');
    stage(() => [inbox, screen.getByTestId('toolbar'), radio]);

    down(inbox);
    fireEvent.pointerUp(inbox, { button: 0 });
    fireEvent.click(inbox, { detail: 1 });
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each([
    ['a[href]', () => Object.assign(document.createElement('a'), { href: '#x' })],
    ['role=tab', () => Object.assign(document.createElement('div'), { role: 'tab' })],
  ])('does not activate under an interactive %s above the radio', (_name, make) => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const radio = radioB();
    const cover = make();
    if (cover.role) cover.setAttribute('role', cover.role);
    document.body.appendChild(cover);
    stage(() => [cover, radio]);

    try {
      down(cover);
      expect(onChange).not.toHaveBeenCalled();
    } finally {
      cover.remove();
    }
  });

  it('does not activate when elementsFromPoint is unavailable (no proof the radio is visible)', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    radioB();
    stage(() => []);
    Reflect.deleteProperty(document, 'elementsFromPoint');

    down(overlay);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('(d) a transparent non-interactive, non-sticky layer above a truly visible radio still activates exactly once', () => {
    const onChange = vi.fn();
    render(<StickyHarness onChange={onChange} />);
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio, screen.getByTestId('scroller')]);

    down(overlay);
    fireEvent.pointerUp(overlay, { button: 0 });
    fireEvent.click(overlay, { detail: 1 });
    fireEvent.click(radio, { detail: 1 });
    expect(onChange.mock.calls).toEqual([['b']]);
  });

  it('a sticky ancestor that holds the radio itself is not a cover', () => {
    const onChange = vi.fn();
    render(
      <div data-testid="sticky-host" style={{ position: 'sticky' }}>
        <Harness onChange={onChange} />
      </div>
    );
    const overlay = screen.getByTestId('overlay');
    const radio = radioB();
    stage(() => [overlay, radio]);

    down(overlay);
    expect(onChange.mock.calls).toEqual([['b']]);
  });
});
