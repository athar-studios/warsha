import { fireEvent, render, screen } from '@testing-library/react';
import React from 'react';
import { describe, expect, it, vi } from 'vitest';

import { radioActivation } from './radioActivation';

function Radio({ onActivate, disabled }: { onActivate: () => void; disabled?: boolean }) {
  return (
    <button type="button" role="radio" aria-checked={false} {...radioActivation(onActivate, { disabled })}>
      choice
    </button>
  );
}

describe('radioActivation (CLEAN-16)', () => {
  it('activates once on primary pointerdown, for mouse, pen and touch', () => {
    for (const pointerType of ['mouse', 'pen', 'touch']) {
      const onActivate = vi.fn();
      const view = render(<Radio onActivate={onActivate} />);
      fireEvent.pointerDown(screen.getByRole('radio'), { button: 0, pointerType });
      expect(onActivate).toHaveBeenCalledTimes(1);
      view.unmount();
    }
  });

  it('swallows the click that follows a handled pointerdown, however long the press was', () => {
    vi.useFakeTimers();
    try {
      const onActivate = vi.fn();
      render(<Radio onActivate={onActivate} />);
      const radio = screen.getByRole('radio');
      fireEvent.pointerDown(radio, { button: 0 });
      vi.advanceTimersByTime(10_000);
      fireEvent.click(radio, { detail: 1 });
      expect(onActivate).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('activates on a click with no pointerdown', () => {
    const onActivate = vi.fn();
    render(<Radio onActivate={onActivate} />);
    fireEvent.click(screen.getByRole('radio'));
    expect(onActivate).toHaveBeenCalledTimes(1);
  });

  it('a keyboard-synthesised click after a click-less pointerdown is not swallowed', () => {
    const onActivate = vi.fn();
    render(<Radio onActivate={onActivate} />);
    const radio = screen.getByRole('radio');
    fireEvent.pointerDown(radio, { button: 0 });
    fireEvent.keyDown(radio, { key: 'Enter' });
    fireEvent.click(radio, { detail: 0 });
    expect(onActivate).toHaveBeenCalledTimes(2);
  });

  it('ignores right and middle buttons', () => {
    const onActivate = vi.fn();
    render(<Radio onActivate={onActivate} />);
    fireEvent.pointerDown(screen.getByRole('radio'), { button: 2 });
    fireEvent.pointerDown(screen.getByRole('radio'), { button: 1 });
    expect(onActivate).not.toHaveBeenCalled();
  });

  it('never activates when disabled', () => {
    const onActivate = vi.fn();
    render(<Radio onActivate={onActivate} disabled />);
    fireEvent.pointerDown(screen.getByRole('radio'), { button: 0 });
    fireEvent.click(screen.getByRole('radio'));
    expect(onActivate).not.toHaveBeenCalled();
  });
});
