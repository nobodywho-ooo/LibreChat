import React from 'react';
import { RecoilRoot } from 'recoil';
import { MemoryRouter } from 'react-router-dom';
import { renderHook } from '@testing-library/react';
import type { TConversation } from 'librechat-data-provider';
import usePageRouteId from '../usePageRouteId';
import store from '~/store';

const renderAt = (path: string, conversation: Partial<TConversation> | null = null) =>
  renderHook(() => usePageRouteId(), {
    wrapper: ({ children }) => (
      <RecoilRoot
        initializeState={({ set }) =>
          set(store.conversationByIndex(0), conversation as TConversation | null)
        }
      >
        <MemoryRouter initialEntries={[path]}>{children}</MemoryRouter>
      </RecoilRoot>
    ),
  }).result.current;

describe('usePageRouteId', () => {
  it('names a full page route by its path', () => {
    expect(renderAt('/projects/p-1/files')).toBe('projects');
    expect(renderAt('/users')).toBe('users');
  });

  it('counts a chat inside a project as the projects page', () => {
    expect(renderAt('/c/convo-1', { conversationId: 'convo-1', chatProjectId: 'p-1' })).toBe(
      'projects',
    );
  });

  it('counts a new chat started in a project as the projects page', () => {
    expect(renderAt('/c/new?projectId=p-1')).toBe('projects');
  });

  it('leaves a chat outside any project to the chat sidebar', () => {
    expect(renderAt('/c/convo-1', { conversationId: 'convo-1' })).toBeUndefined();
  });

  it('ignores a stored conversation the route has already left', () => {
    expect(
      renderAt('/c/convo-2', { conversationId: 'convo-1', chatProjectId: 'p-1' }),
    ).toBeUndefined();
  });
});
