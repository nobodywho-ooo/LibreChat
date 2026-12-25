import React from 'react';
import '@testing-library/jest-dom';
import { render, screen } from '@testing-library/react';
import Header from '../Header';

const codeConversation = {
  conversationId: 'convo-1',
  codeEnvironmentMode: 'attached',
  codeWorkspaces: [{ environmentId: 'env', workspaceId: 'ws' }],
};
const mockConversation: { current: Record<string, unknown> | null } = {
  current: codeConversation,
};

jest.mock('react-router-dom', () => ({
  useParams: () => ({ conversationId: 'convo-1' }),
}));
jest.mock('librechat-data-provider', () => ({
  getConfigDefaults: () => ({ interface: {} }),
  Constants: { NEW_CONVO: 'new' },
  PermissionTypes: { TEMPORARY_CHAT: 'temp' },
  Permissions: { USE: 'use' },
  isForcedTemporaryRetention:
    jest.requireActual('librechat-data-provider').isForcedTemporaryRetention,
}));
jest.mock('@librechat/chat/react', () => ({ useIsSubmitting: () => false }));
jest.mock('~/data-provider', () => ({ useGetStartupConfig: () => ({ data: undefined }) }));
jest.mock('~/hooks', () => ({ useHasAccess: () => false }));
jest.mock('~/Providers', () => ({
  useChatContext: () => ({ conversation: mockConversation.current }),
}));
jest.mock('../Menus', () => ({
  HeaderMenu: jest.fn(() => <div data-testid="header-menu" />),
}));
jest.mock('../TemporaryChat', () => ({
  TemporaryChatIndicator: () => null,
}));
jest.mock('../Trace', () => ({ useTraceControl: () => ({ show: false }) }));
jest.mock('../BackgroundTasks', () => ({
  BackgroundTasksButton: jest.fn(() => <div data-testid="conversation-tasks" />),
}));
jest.mock('../SubagentThreadLink', () => ({
  __esModule: true,
  default: () => <span data-testid="parent-thread-link" />,
}));

describe('Header', () => {
  const backgroundTasks = jest.requireMock('../BackgroundTasks').BackgroundTasksButton as jest.Mock;
  const headerMenu = jest.requireMock('../Menus').HeaderMenu as jest.Mock;

  beforeEach(() => {
    backgroundTasks.mockClear();
    headerMenu.mockClear();
    mockConversation.current = codeConversation;
  });

  test('offers the overflow menu and the running tasks of the conversation', () => {
    render(<Header />);

    expect(screen.getByTestId('header-menu')).toBeInTheDocument();
    expect(backgroundTasks.mock.calls[0][0]).toMatchObject({ conversationId: 'convo-1' });
    expect(screen.queryByTestId('parent-thread-link')).not.toBeInTheDocument();
  });

  test('leads a child thread back to its parent and leaves its tasks to the parent', () => {
    render(<Header parentConversationId="parent" />);

    expect(screen.getByTestId('parent-thread-link')).toBeInTheDocument();
    expect(backgroundTasks).not.toHaveBeenCalled();
  });

  test('offers the pull request through the overflow menu for a code conversation', () => {
    render(<Header />);
    expect(headerMenu.mock.calls[0][0]).toMatchObject({ pullRequestConversationId: 'convo-1' });
  });

  test('offers the overflow menu no pull request for a child thread', () => {
    render(<Header parentConversationId="parent" />);
    expect(headerMenu.mock.calls[0][0].pullRequestConversationId).toBeUndefined();
  });

  test('offers the overflow menu no pull request for an ordinary conversation', () => {
    mockConversation.current = {
      conversationId: 'convo-1',
      codeEnvironmentMode: 'without_attached',
    };
    render(<Header />);
    expect(headerMenu.mock.calls[0][0].pullRequestConversationId).toBeUndefined();
  });

  test('offers no pull request while the context still holds the previous chat', () => {
    mockConversation.current = { ...codeConversation, conversationId: 'other' };
    render(<Header />);
    expect(headerMenu.mock.calls[0][0].pullRequestConversationId).toBeUndefined();
  });
});
