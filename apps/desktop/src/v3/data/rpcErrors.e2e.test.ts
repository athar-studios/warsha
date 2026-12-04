import { describe, it, expect } from 'vitest';

import { describeRpcError, isMissingProviderCredentials } from './rpcErrors';
const t = (key: string): string => key;
describe('first run prerequisites', () => {
  it.each([{ data: { kind: 'git_missing' } }, new Error('cannot initialize repository')])(
    'explains Git without raw RPC detail',
    (error) => {
      expect(describeRpcError(error, t)).toEqual({ key: 'home.errors.git_missing', detail: '' });
    }
  );
  it.each([
    { data: { kind: 'provider_no_credentials' } },
    new Error('No active credentials for provider: open_router'),
    'Model not found: No active credentials',
  ])('recognizes missing credentials', (error) => {
    expect(isMissingProviderCredentials(error)).toBe(true);
    expect(describeRpcError(error, t).key).toBe('home.errors.provider_no_credentials');
  });
});
