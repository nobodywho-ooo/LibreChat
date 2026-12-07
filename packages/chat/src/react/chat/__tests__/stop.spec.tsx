/**
 * @jest-environment jsdom
 */
import React from 'react';
import { Constants } from 'librechat-data-provider';
import { useAtomValue, useSetAtom, getDefaultStore } from 'jotai';
import { act, renderHook, waitFor } from '@testing-library/react';
import type { TSubmission, TConversation } from 'librechat-data-provider';
import type { ChatHost, ChatMessageCache } from '../host';
import {
  activeGenerationCreatedAtByConvoId,
  activeGenerationProtocolVersionByConvoId,
} from '../../generation';
import { submissionByIndex, clearSubmissions } from '../../submission';
import { createTurnServices } from '../__fixtures__/services';
import { ChatHostProvider } from '../host';
import { useAbortCleanup } from '../abort';
import useChatHelpers from '../helpers';

const mockAbortStream = jest.fn();

const noop = () => undefined;
const turnServices = createTurnServices();
const cache: ChatMessageCache = {
  read: () => undefined,
  write: noop,
  subscribe: () => noop,
  revision: () => 0,
  refetchMessages: jest.fn(),
  refetchActiveJobs: jest.fn(),
  refetchStreamStatus: jest.fn(),
  invalidateMessages: jest.fn(),
  messagesUpdatedAt: () => undefined,
  reloadMessages: () => Promise.resolve(),
};

/** A host with no app behind it: one fixed pane conversation and the abort under test. */
const createHost = (conversation: TConversation | null): ChatHost => ({
  usePaneConversation: () => ({ conversation, setConversation: noop }),
  useNewConversation: () => noop,
  useTurnServices: () => turnServices,
  useLatestMessage: () => null,
  useLatestMessageId: () => null,
  useSetSiblingIdx: () => noop,
  useAbortStream: () => mockAbortStream,
  useMessageCache: () => cache,
  useFeedbackEnabled: () => false,
  getMappingOptions: () => ({}),
  useMessages: () => ({ messages: null, isLoading: false, isFetching: false }),
});

const INDEX = 0;
const OTHER_INDEX = 1;

const submission = (id: string) =>
  ({ userMessage: { messageId: id, text: id } }) as unknown as TSubmission;

function setup() {
  const handles: {
    captureSubmission?: ReturnType<typeof useAbortCleanup>['captureSubmission'];
    clearSubmissionsUnlessReplaced?: ReturnType<
      typeof useAbortCleanup
    >['clearSubmissionsUnlessReplaced'];
    setSubmission?: (value: TSubmission | null) => void;
    setOtherSubmission?: (value: TSubmission | null) => void;
  } = {};
  const current: { submission: TSubmission | null; otherSubmission: TSubmission | null } = {
    submission: null,
    otherSubmission: null,
  };

  function Harness() {
    const cleanup = useAbortCleanup(INDEX);
    handles.captureSubmission = cleanup.captureSubmission;
    handles.clearSubmissionsUnlessReplaced = cleanup.clearSubmissionsUnlessReplaced;
    handles.setSubmission = useSetAtom(submissionByIndex(INDEX));
    handles.setOtherSubmission = useSetAtom(submissionByIndex(OTHER_INDEX));
    current.submission = useAtomValue(submissionByIndex(INDEX));
    current.otherSubmission = useAtomValue(submissionByIndex(OTHER_INDEX));
    return null;
  }

  const wrapper = ({ children }: { children: React.ReactNode }) => (
    <>
      <Harness />
      {children}
    </>
  );
  renderHook(() => null, { wrapper });
  return { handles, current };
}

afterEach(() => {
  clearSubmissions(getDefaultStore());
});

describe('useAbortCleanup', () => {
  it('clears all submissions when the captured submission is still current', async () => {
    const { handles, current } = setup();
    const aborted = submission('aborted-run');

    act(() => {
      handles.setSubmission!(aborted);
      handles.setOtherSubmission!(submission('added-pane'));
    });

    const captured = handles.captureSubmission!();
    expect(captured).toBe(aborted);

    act(() => {
      handles.clearSubmissionsUnlessReplaced!(captured);
    });

    await waitFor(() => expect(current.submission).toBeNull());
    expect(current.otherSubmission).toBeNull();
  });

  it('keeps a submission that replaced the aborted one while the abort was in flight', async () => {
    const { handles, current } = setup();
    const aborted = submission('aborted-run');
    const nextRun = submission('next-run');

    act(() => {
      handles.setSubmission!(aborted);
    });
    const captured = handles.captureSubmission!();

    // The final SSE landed and the user started the next run before the
    // abort HTTP response resolved.
    act(() => {
      handles.setSubmission!(nextRun);
    });
    act(() => {
      handles.clearSubmissionsUnlessReplaced!(captured);
    });

    await new Promise((resolve) => setTimeout(resolve, 25));
    expect(current.submission).toBe(nextRun);
  });

  it('keeps a new submission even when the abort started with none captured', async () => {
    const { handles, current } = setup();
    const nextRun = submission('started-after-abort');

    const captured = handles.captureSubmission!();
    expect(captured).toBeNull();

    act(() => {
      handles.setSubmission!(nextRun);
    });
    act(() => {
      handles.clearSubmissionsUnlessReplaced!(captured);
    });

    await new Promise((resolve) => setTimeout(resolve, 25));
    expect(current.submission).toBe(nextRun);
  });

  it('still clears when the submission was already nulled elsewhere', async () => {
    const { handles, current } = setup();
    const aborted = submission('aborted-run');

    act(() => {
      handles.setSubmission!(aborted);
      handles.setOtherSubmission!(submission('added-pane'));
    });
    const captured = handles.captureSubmission!();

    act(() => {
      handles.setSubmission!(null);
    });
    act(() => {
      handles.clearSubmissionsUnlessReplaced!(captured);
    });

    await waitFor(() => expect(current.otherSubmission).toBeNull());
    expect(current.submission).toBeNull();
  });
});

describe('useChatHelpers stopGenerating', () => {
  let currentSubmission: TSubmission | null = null;

  function setupStop(conversationId: string, generationCreatedAt: number | null = 41) {
    const stoppedSubmission = submission('stopped-run');
    function SubmissionProbe() {
      currentSubmission = useAtomValue(submissionByIndex(INDEX));
      return null;
    }
    const store = getDefaultStore();
    store.set(submissionByIndex(INDEX), stoppedSubmission);
    store.set(activeGenerationCreatedAtByConvoId(conversationId), generationCreatedAt);
    store.set(
      activeGenerationProtocolVersionByConvoId(conversationId),
      generationCreatedAt != null ? 2 : 1,
    );
    const host = createHost({ conversationId, endpoint: 'agents' } as TConversation);
    const wrapper = ({ children }: { children: React.ReactNode }) => (
      <ChatHostProvider host={host}>
        <SubmissionProbe />
        {children}
      </ChatHostProvider>
    );
    return {
      ...renderHook(() => useChatHelpers(INDEX), { wrapper }),
      stoppedSubmission,
    };
  }

  beforeEach(() => {
    currentSubmission = null;
    mockAbortStream.mockReset();
    jest.mocked(cache.refetchMessages).mockClear();
    jest.mocked(cache.refetchActiveJobs).mockClear();
    jest.mocked(cache.refetchStreamStatus).mockClear();
    jest.spyOn(console, 'log').mockImplementation(() => undefined);
  });

  afterEach(() => {
    jest.restoreAllMocks();
  });

  it.each([String(Constants.NEW_CONVO), 'convo-held'])(
    'keeps the stopped submission attached for terminal reconciliation in %s',
    async (conversationId) => {
      mockAbortStream.mockResolvedValue({
        success: true,
        aborted: 'convo-resolved',
        generationProtocolVersion: 2,
      });
      const { result, stoppedSubmission } = setupStop(conversationId);

      await act(async () => {
        await result.current.stopGenerating();
      });

      expect(currentSubmission).toBe(stoppedSubmission);
      expect(cache.refetchActiveJobs).toHaveBeenCalled();
    },
  );

  it('fences abort to the attached generation epoch', async () => {
    mockAbortStream.mockResolvedValue({ success: true, aborted: 'convo-held' });

    const { result } = setupStop('convo-held', 41);
    await act(async () => {
      await result.current.stopGenerating();
    });

    expect(mockAbortStream).toHaveBeenCalledWith({
      conversationId: 'convo-held',
      generationCreatedAt: 41,
    });
  });

  it('releases the submission when abort targets a replaced generation', async () => {
    jest.spyOn(console, 'error').mockImplementation(() => undefined);
    mockAbortStream.mockRejectedValue({
      response: {
        status: 409,
        data: { code: 'RUN_REPLACED', generationProtocolVersion: 2 },
      },
    });

    const { result } = setupStop('convo-held', 41);
    await act(async () => {
      await result.current.stopGenerating();
    });

    await waitFor(() => expect(currentSubmission).toBeNull());
    expect(cache.refetchActiveJobs).toHaveBeenCalled();
  });

  it('keeps Stop inert before the generation epoch is known', async () => {
    const { result, stoppedSubmission } = setupStop('convo-held', null);

    await act(async () => {
      await result.current.stopGenerating();
    });

    expect(mockAbortStream).not.toHaveBeenCalled();
    expect(currentSubmission).toBe(stoppedSubmission);
  });

  it('refetches the terminal state when abort persistence fails', async () => {
    mockAbortStream.mockResolvedValue({
      success: true,
      aborted: 'convo-held',
      persistenceFailed: true,
      generationProtocolVersion: 2,
    });
    const { result, stoppedSubmission } = setupStop('convo-held');

    await act(async () => {
      await result.current.stopGenerating();
    });

    expect(mockAbortStream).toHaveBeenCalledWith({
      conversationId: 'convo-held',
      generationCreatedAt: 41,
    });
    expect(cache.refetchMessages).toHaveBeenCalledWith('convo-held');
    expect(cache.refetchStreamStatus).toHaveBeenCalledWith('convo-held');
    expect(currentSubmission).toBe(stoppedSubmission);
  });

  it('refetches the terminal state when natural completion already settled the run', async () => {
    mockAbortStream.mockResolvedValue({
      success: false,
      settled: true,
      code: 'RUN_ALREADY_SETTLED',
      streamId: 'convo-held',
      terminalStatus: 'complete',
      generationProtocolVersion: 2,
    });
    const { result, stoppedSubmission } = setupStop('convo-held');

    await act(async () => {
      await result.current.stopGenerating();
    });

    expect(currentSubmission).toBe(stoppedSubmission);
    expect(cache.refetchMessages).toHaveBeenCalledWith('convo-held');
    expect(cache.refetchStreamStatus).toHaveBeenCalledWith('convo-held');
  });

  it('keeps the submission attached for an unknown abort outcome', async () => {
    jest.spyOn(console, 'error').mockImplementation(() => undefined);
    mockAbortStream.mockRejectedValue({ response: { status: 503 } });
    const { result, stoppedSubmission } = setupStop('convo-held');

    await act(async () => {
      await result.current.stopGenerating();
    });

    expect(currentSubmission).toBe(stoppedSubmission);
    expect(cache.refetchActiveJobs).toHaveBeenCalled();
    expect(cache.refetchStreamStatus).toHaveBeenCalledWith('convo-held');
  });

  it('releases the submission when abort authoritatively returns 404', async () => {
    jest.spyOn(console, 'error').mockImplementation(() => undefined);
    mockAbortStream.mockRejectedValue({ response: { status: 404 } });
    const { result } = setupStop('convo-held');

    await act(async () => {
      await result.current.stopGenerating();
    });

    await waitFor(() => expect(currentSubmission).toBeNull());
  });
});
