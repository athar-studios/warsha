import { render, screen, fireEvent } from '@testing-library/react';
import type { RunId } from '@warsha/client';
import { I18nProvider } from '@warsha/i18n/v3';
import { vi, it, expect } from 'vitest';

import { GateArtifacts } from './GateArtifacts';
vi.mock('../data', () => ({
  useArtifacts: () => ({
    status: 'ready',
    data: [
      {
        name: 'prd_spec.md',
        stage: 'prd_spec',
        version: 1,
        content: Array.from({ length: 20 }, (_, i) => `Specification line ${i}`).join('\n'),
      },
    ],
  }),
}));
it('shows Gate B specification inline with bounded collapsed expansion and automatic direction', () => {
  const { container } = render(
    <I18nProvider initialLocale="en">
      <GateArtifacts runId={'run' as RunId} stage="gate_b" />
    </I18nProvider>
  );
  expect(screen.getByText('prd_spec.md')).toBeTruthy();
  const details = container.querySelector('details')!;
  expect(details.open).toBe(false);
  fireEvent.click(screen.getByText('Expand full artifact'));
  expect(details.open).toBe(true);
  expect(container.querySelector('pre[dir="auto"]')).toBeTruthy();
});
