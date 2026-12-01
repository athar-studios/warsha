import { fireEvent, render, screen } from '@testing-library/react';
import React from 'react';
import { describe, expect, it, vi } from 'vitest';

import { Segmented } from './Segmented';

describe('Segmented primitive', () => {
  const options = [
    { value: 'simple', label: 'بسيط' },
    { value: 'advanced', label: 'متقدم' },
  ];

  it('renders radiogroup with radio buttons', () => {
    render(<Segmented options={options} value="simple" onChange={() => {}} />);
    expect(screen.getByRole('radiogroup')).toBeInTheDocument();
    const radioSimple = screen.getByRole('radio', { name: 'بسيط' });
    expect(radioSimple).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByRole('radio', { name: 'متقدم' })).toHaveAttribute('aria-checked', 'false');
  });

  it('calls onChange on click', () => {
    const handleChange = vi.fn();
    render(<Segmented options={options} value="simple" onChange={handleChange} />);
    fireEvent.click(screen.getByRole('radio', { name: 'متقدم' }));
    expect(handleChange).toHaveBeenCalledWith('advanced');
  });

  it('forwards data-action and data-testid', () => {
    render(
      <Segmented
        options={options}
        value="simple"
        onChange={() => {}}
        data-action="view.mode"
        data-testid="mode-segmented"
      />
    );
    expect(screen.getByTestId('mode-segmented')).toHaveAttribute('data-action', 'view.mode');
  });
  // CLEAN-16 (replaces the CLEAN-10 pointer-events assertions): the container/buttons carry NO inline
  // pointer-events override; a press activates on pointerdown and on click, exactly once per gesture.
  describe('activation (CLEAN-16)', () => {
    it('sets no inline pointer-events on the container, the buttons or the label', () => {
      render(<Segmented options={options} value="simple" onChange={() => {}} />);
      expect(screen.getByRole('radiogroup').style.pointerEvents).toBe('');
      for (const radio of screen.getAllByRole('radio')) {
        expect(radio.style.pointerEvents).toBe('');
        expect((radio.firstElementChild as HTMLElement).style.pointerEvents).toBe('');
      }
    });

    it('activates once on primary pointerdown alone', () => {
      const handleChange = vi.fn();
      render(<Segmented options={options} value="simple" onChange={handleChange} />);
      fireEvent.pointerDown(screen.getByRole('radio', { name: 'متقدم' }), { button: 0 });
      expect(handleChange).toHaveBeenCalledTimes(1);
      expect(handleChange).toHaveBeenCalledWith('advanced');
    });

    it('does not double-fire on the click that follows a handled pointerdown', () => {
      const handleChange = vi.fn();
      render(<Segmented options={options} value="simple" onChange={handleChange} />);
      const radio = screen.getByRole('radio', { name: 'متقدم' });
      fireEvent.pointerDown(radio, { button: 0 });
      fireEvent.pointerUp(radio, { button: 0 });
      fireEvent.click(radio, { detail: 1 });
      expect(handleChange).toHaveBeenCalledTimes(1);
      // The next gesture works again.
      fireEvent.pointerDown(radio, { button: 0 });
      fireEvent.click(radio, { detail: 1 });
      expect(handleChange).toHaveBeenCalledTimes(2);
    });

    it('activates once on a click with no pointerdown (keyboard-synthesised / assistive tech)', () => {
      const handleChange = vi.fn();
      render(<Segmented options={options} value="simple" onChange={handleChange} />);
      fireEvent.click(screen.getByRole('radio', { name: 'متقدم' }), { detail: 0 });
      expect(handleChange).toHaveBeenCalledTimes(1);
    });

    it('a click whose label child was the target resolves to the button once', () => {
      const handleChange = vi.fn();
      render(<Segmented options={options} value="simple" onChange={handleChange} />);
      const label = screen.getByText('متقدم');
      fireEvent.pointerDown(label, { button: 0 });
      fireEvent.click(label, { detail: 1 });
      expect(handleChange).toHaveBeenCalledTimes(1);
      expect(handleChange).toHaveBeenCalledWith('advanced');
    });

    it('does not activate on right or middle pointerdown', () => {
      const handleChange = vi.fn();
      render(<Segmented options={options} value="simple" onChange={handleChange} />);
      const radio = screen.getByRole('radio', { name: 'متقدم' });
      fireEvent.pointerDown(radio, { button: 2 });
      fireEvent.pointerDown(radio, { button: 1 });
      expect(handleChange).not.toHaveBeenCalled();
    });

    it('does not activate disabled options or a disabled group', () => {
      const handleChange = vi.fn();
      const { rerender } = render(
        <Segmented
          options={[options[0], { ...options[1], disabled: true }]}
          value="simple"
          onChange={handleChange}
        />
      );
      const radio = screen.getByRole('radio', { name: 'متقدم' });
      fireEvent.pointerDown(radio, { button: 0 });
      fireEvent.click(radio);
      rerender(<Segmented options={options} value="simple" onChange={handleChange} disabled />);
      fireEvent.pointerDown(screen.getByRole('radio', { name: 'متقدم' }), { button: 0 });
      fireEvent.click(screen.getByRole('radio', { name: 'متقدم' }));
      expect(handleChange).not.toHaveBeenCalled();
    });

    it('keyboard still works: arrows move and select, Space/Enter select', () => {
      const handleChange = vi.fn();
      render(<Segmented options={options} value="simple" onChange={handleChange} />);
      const simple = screen.getByRole('radio', { name: 'بسيط' });
      fireEvent.keyDown(simple, { key: 'ArrowRight' });
      expect(handleChange).toHaveBeenLastCalledWith('advanced');
      fireEvent.keyDown(simple, { key: 'Enter' });
      expect(handleChange).toHaveBeenLastCalledWith('simple');
      fireEvent.keyDown(simple, { key: ' ' });
      expect(handleChange).toHaveBeenCalledTimes(3);
    });

    it('selection survives the pressed button being replaced before any click is dispatched', () => {
      const handleChange = vi.fn();
      function Harness({ epoch }: { epoch: number }) {
        // A new key per render replaces the DOM nodes, to simulate a down/up target mismatch (a hypothesis only; the WebView2 cause is unconfirmed).
        return (
          <div key={epoch}>
            <Segmented options={options} value="simple" onChange={handleChange} />
          </div>
        );
      }
      const { rerender } = render(<Harness epoch={1} />);
      const pressed = screen.getByRole('radio', { name: 'متقدم' });
      fireEvent.pointerDown(pressed, { button: 0 });
      rerender(<Harness epoch={2} />);
      expect(pressed.isConnected).toBe(false);
      // No click is ever dispatched (pointerup landed on a different element).
      expect(handleChange).toHaveBeenCalledTimes(1);
      expect(handleChange).toHaveBeenCalledWith('advanced');
    });
  });
});
