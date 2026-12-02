import { RecoilRoot } from 'recoil';
import { renderHook } from '@testing-library/react';
import type { TPullRequestConnection, TStartupConfig } from 'librechat-data-provider';
import type { PropsWithChildren } from 'react';
import { useSettingsContext } from '../context';

let mockStartup: Partial<TStartupConfig> | undefined;
let mockConnection: TPullRequestConnection | undefined;

jest.mock('~/hooks', () => ({
  useAuthContext: () => ({ user: undefined }),
  useHasAccess: () => false,
  useGetAgentsConfig: () => ({ agentsConfig: undefined }),
}));

jest.mock('~/hooks/usePersonalizationAccess', () => () => ({
  hasAnyPersonalizationFeature: false,
  hasMemoryOptOut: false,
}));

jest.mock('~/data-provider', () => ({
  useGetStartupConfig: () => ({ data: mockStartup }),
  usePullRequestConnectionStatus: () => mockConnection,
}));

jest.mock('../../SettingsTabs/ProviderKeys/useProviderKeys', () => () => []);

const wrapper = ({ children }: PropsWithChildren) => <RecoilRoot>{children}</RecoilRoot>;

describe('useSettingsContext connected accounts', () => {
  afterEach(() => {
    mockStartup = undefined;
    mockConnection = undefined;
  });

  const hasConnect = () =>
    renderHook(() => useSettingsContext(), { wrapper }).result.current.hasPullRequestConnect;

  it('offers the section when the deployment advertises an app, before the status loads', () => {
    mockStartup = { pullRequestsConnect: 'github' };
    expect(hasConnect()).toBe(true);
  });

  it('hides the section once the server says no app is configured', () => {
    mockStartup = { pullRequestsConnect: 'github' };
    mockConnection = { configured: false, connected: false };
    expect(hasConnect()).toBe(false);
  });

  it('keeps the section while a stored grant outlives its app', () => {
    mockStartup = { pullRequestsConnect: 'github' };
    mockConnection = { configured: false, connected: true };
    expect(hasConnect()).toBe(true);
  });

  it('offers the section for a surviving grant when no app is advertised any more', () => {
    mockStartup = { pullRequestsEnabled: true };
    mockConnection = { configured: false, connected: true };
    expect(hasConnect()).toBe(true);
  });

  it('never offers the section when the deployment advertises no app', () => {
    mockConnection = { configured: true, provider: 'github', connected: false };
    expect(hasConnect()).toBe(false);
  });
});
