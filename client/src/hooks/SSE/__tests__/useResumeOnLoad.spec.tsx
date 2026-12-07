import { RecoilRoot } from 'recoil';
import { renderHook, act } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { useResumeOnLoad, pendingApprovalActionFamily } from '@librechat/chat/react';
import { Constants, ContentTypes, QueryKeys, RetentionMode } from 'librechat-data-provider';
import { isSubmittingFamily, resetSubmitting, submissionByIndex } from '@librechat/chat/react';
import { activeGenerationCreatedAtByConvoId, submissionStartFamily } from '@librechat/chat/react';
import {
  Provider as JotaiProvider,
  createStore,
  useAtomValue,
  useSetAtom,
  getDefaultStore,
} from 'jotai';
import type { Agents, TMessage, TConversation, TSubmission } from 'librechat-data-provider';
import type { MutableSnapshot } from 'recoil';
import type { ReactNode } from 'react';
import { ChatSettingsContext, defaultChatSettings } from '~/Providers/ChatSettingsContext';
import { siblingIdxFamily, siblingKey } from '~/components/Chat/Messages/Thread/state';
import { usePaneConversation } from '~/routes/ChatSettings';
import { StreamHostTestProvider } from 'test/streamHost';
import { ChatHostTestProvider } from 'test/chatHost';
import store from '~/store';

const mockUseStreamStatus = jest.fn();
const mockUseActiveJobs = jest.fn();
let mockStartupConfig: { interface?: { retentionMode?: RetentionMode } } | undefined;
let mockStartupConfigSettled = true;
let mockFileMap: Record<string, { llmDeliveryPath?: 'provider' | 'text' | 'none' }> = {};

jest.mock('~/Providers', () => ({
  useFileMapContext: () => mockFileMap,
}));

jest.mock('~/data-provider', () => ({
  useStreamStatus: (conversationId: string | undefined, enabled: boolean) =>
    mockUseStreamStatus(conversationId, enabled),
  useActiveJobs: (enabled?: boolean) => mockUseActiveJobs(enabled),
  streamStatusQueryKey: (conversationId: string) => ['streamStatus', conversationId],
}));

const CONVERSATION_ID = 'conv-current';
const STALE_CONVERSATION_ID = 'conv-stale';
const USER_MESSAGE_ID = 'user-message-1';
const RESPONSE_MESSAGE_ID = 'user-message-1_';

function buildConversation(conversationId = CONVERSATION_ID): TConversation {
  return {
    conversationId,
    endpoint: 'agents',
  } as TConversation;
}

function buildUserMessage(
  conversationId: string | null = CONVERSATION_ID,
  messageId = USER_MESSAGE_ID,
): TMessage {
  return {
    text: 'Hello',
    sender: 'User',
    messageId,
    conversationId,
    isCreatedByUser: true,
    parentMessageId: Constants.NO_PARENT,
  } as TMessage;
}

function buildSubmission(conversationId: string | null | undefined): TSubmission {
  return {
    messages: [],
    isTemporary: false,
    endpointOption: { endpoint: 'agents' },
    conversation: { conversationId },
    userMessage: buildUserMessage(null),
    initialResponse: {
      text: '',
      sender: 'Assistant',
      messageId: RESPONSE_MESSAGE_ID,
      conversationId,
      isCreatedByUser: false,
      parentMessageId: USER_MESSAGE_ID,
    } as TMessage,
  } as unknown as TSubmission;
}

function renderUseResumeOnLoad({
  messages = [],
  getMessages: getMessagesOverride,
  submission = null,
  isSubmitting = false,
  attachedGenerationCreatedAt = null,
  conversationId = CONVERSATION_ID,
  messagesLoaded = true,
  onSubmission,
  siblingIndexParentId,
  onSiblingIndex,
  submissionStart,
  onSubmissionStart,
  seedJotai,
  seedQueryClient,
}: {
  messages?: TMessage[];
  getMessages?: () => TMessage[] | undefined;
  submission?: TSubmission | null;
  isSubmitting?: boolean;
  attachedGenerationCreatedAt?: number | null;
  conversationId?: string;
  messagesLoaded?: boolean;
  onSubmission?: (submission: TSubmission | null) => void;
  siblingIndexParentId?: string;
  onSiblingIndex?: (siblingIndex: number) => void;
  submissionStart?: number;
  onSubmissionStart?: (submissionStart: number | null) => void;
  seedJotai?: (store: ReturnType<typeof createStore>) => void;
  seedQueryClient?: (client: QueryClient) => void;
}) {
  const getMessages = jest.fn(getMessagesOverride ?? (() => messages));
  const jotaiStore = createStore();
  if (submissionStart != null) {
    jotaiStore.set(submissionStartFamily(0), submissionStart);
  }
  jotaiStore.set(activeGenerationCreatedAtByConvoId(conversationId), attachedGenerationCreatedAt);
  seedJotai?.(jotaiStore);
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  seedQueryClient?.(queryClient);
  let setSubmissionState: ((submission: TSubmission | null) => void) | undefined;
  let setIsSubmittingState: ((value: boolean) => void) | undefined;
  let setAttachedEpochState: ((value: number | null) => void) | undefined;
  const initializeState = (snapshot: MutableSnapshot) => {
    snapshot.set(store.conversationByIndex(0), buildConversation(conversationId));
    jotaiStore.set(submissionByIndex(0), submission);
    jotaiStore.set(isSubmittingFamily(0), isSubmitting);
  };

  const SubmissionProbe = () => {
    const currentSubmission = useAtomValue(submissionByIndex(0));
    setSubmissionState = useSetAtom(submissionByIndex(0));
    setIsSubmittingState = useSetAtom(isSubmittingFamily(0));
    setAttachedEpochState = useSetAtom(activeGenerationCreatedAtByConvoId(conversationId));
    onSubmission?.(currentSubmission);
    return null;
  };
  const SubmissionStartProbe = () => {
    const currentStart = useAtomValue(submissionStartFamily(0));
    onSubmissionStart?.(currentStart);
    return null;
  };
  const SiblingIndexProbe = () => {
    const siblingIndex = useAtomValue(siblingIdxFamily(siblingKey(siblingIndexParentId)));
    if (siblingIndexParentId) {
      onSiblingIndex?.(siblingIndex);
    }
    return null;
  };

  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>
      <JotaiProvider store={jotaiStore}>
        <RecoilRoot initializeState={initializeState}>
          <ChatHostTestProvider>
            <StreamHostTestProvider>
              <SubmissionProbe />
              <SubmissionStartProbe />
              <SiblingIndexProbe />
              <ChatSettingsContext.Provider
                value={{
                  ...defaultChatSettings,
                  usePaneConversation,
                  config: {
                    ...defaultChatSettings.config,
                    retentionMode: mockStartupConfig?.interface?.retentionMode,
                    loaded: mockStartupConfigSettled,
                  },
                }}
              >
                {children}
              </ChatSettingsContext.Provider>
            </StreamHostTestProvider>
          </ChatHostTestProvider>
        </RecoilRoot>
      </JotaiProvider>
    </QueryClientProvider>
  );

  return {
    queryClient,
    jotaiStore,
    getMessages,
    setSubmission: (nextSubmission: TSubmission | null) => setSubmissionState?.(nextSubmission),
    setIsSubmitting: (value: boolean) => setIsSubmittingState?.(value),
    setAttachedGenerationCreatedAt: (value: number | null) => setAttachedEpochState?.(value),
    ...renderHook(
      (props?: { conversationId?: string }) =>
        useResumeOnLoad(props?.conversationId ?? conversationId, getMessages, 0, messagesLoaded),
      { wrapper, initialProps: { conversationId } },
    ),
  };
}

afterEach(() => {
  resetSubmitting(getDefaultStore());
});

describe('useResumeOnLoad', () => {
  beforeEach(() => {
    jest.spyOn(console, 'log').mockImplementation(() => undefined);
    mockUseStreamStatus.mockReset();
    mockUseStreamStatus.mockReturnValue({
      data: undefined,
      isSuccess: false,
      isFetching: false,
    });
    mockUseActiveJobs.mockReset();
    mockUseActiveJobs.mockReturnValue({ data: { activeJobIds: [] }, dataUpdatedAt: 1 });
    mockFileMap = {};
  });

  afterEach(() => {
    jest.restoreAllMocks();
  });

  it('does not check for resume when a null-conversation submission matches a loaded user message', () => {
    renderUseResumeOnLoad({
      submission: buildSubmission(null),
      messages: [buildUserMessage(CONVERSATION_ID)],
    });

    expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, false);
  });

  it('checks for resume when the active submission belongs to a different conversation', () => {
    renderUseResumeOnLoad({
      submission: buildSubmission(STALE_CONVERSATION_ID),
      messages: [buildUserMessage(CONVERSATION_ID)],
    });

    expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
  });

  it('checks for resume when a null-conversation submission cannot be matched to loaded messages', () => {
    renderUseResumeOnLoad({
      submission: buildSubmission(null),
      messages: [buildUserMessage(CONVERSATION_ID, 'different-user-message')],
    });

    expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
  });

  it('stops checking for resume after loaded messages prove a null-conversation submission belongs to the route', () => {
    const submission = buildSubmission(null);
    let messages: TMessage[] = [];
    const { rerender } = renderUseResumeOnLoad({
      submission,
      getMessages: () => messages,
    });

    expect(mockUseStreamStatus).toHaveBeenLastCalledWith(CONVERSATION_ID, true);

    messages = [buildUserMessage(CONVERSATION_ID)];
    rerender();

    expect(mockUseStreamStatus).toHaveBeenLastCalledWith(CONVERSATION_ID, false);
  });

  describe('a run started by another client', () => {
    /** Mirrors `ACTIVE_JOB_REARM_INTERVAL_MS` in the hook. */
    const ACTIVE_JOB_REARM_INTERVAL_MS = 5_000;

    const INACTIVE_STATUS = {
      isSuccess: true,
      isFetching: false,
      data: { active: false },
    };

    const ACTIVE_STATUS = {
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        createdAt: 4242,
        streamId: CONVERSATION_ID,
        resumeState: {
          aggregatedContent: [{ type: ContentTypes.TEXT, text: 'partial' }],
          responseMessageId: RESPONSE_MESSAGE_ID,
          userMessage: { messageId: USER_MESSAGE_ID, conversationId: CONVERSATION_ID },
        },
      },
    };

    it('stops asking about a conversation once it has answered inactive', async () => {
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender } = renderUseResumeOnLoad({ messages: [] });
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);

      rerender();

      /** Documents the gap this suite's next case closes: the status query is
       *  the only thing that could notice another client's run, and it is now
       *  switched off for the rest of this conversation's mount. */
      expect(mockUseStreamStatus).toHaveBeenLastCalledWith(CONVERSATION_ID, false);
    });

    it('attaches when a job for the viewed conversation becomes active elsewhere', async () => {
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
      });
      await act(async () => {
        await Promise.resolve();
      });
      expect(observedSubmissions[observedSubmissions.length - 1]).toBeNull();

      /** Another tab (or another device) sends into this same conversation.
       *  `/chat/active` is scoped to the user, not to the client that started
       *  the run, so this pane can see it — and it refetches on focus. */
      mockUseStreamStatus.mockClear();
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      mockUseStreamStatus.mockReturnValue(ACTIVE_STATUS);
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      /** Re-armed: the status query re-opens off the announcement... */
      expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
      /** ...and closes again once the attachment exists, rather than staying
       *  open for the run's whole lifetime. */
      expect(mockUseStreamStatus).toHaveBeenLastCalledWith(CONVERSATION_ID, false);
      const attached = observedSubmissions[observedSubmissions.length - 1] as
        | (TSubmission & { resumeStreamId?: string; resumeGenerationCreatedAt?: number })
        | null;
      expect(attached?.resumeStreamId).toBe(CONVERSATION_ID);
      expect(attached?.resumeGenerationCreatedAt).toBe(4242);
    });

    it('restores the composer approval surface from the authoritative status snapshot', async () => {
      const pendingAction: Agents.PendingAction = {
        actionId: 'action-1',
        streamId: CONVERSATION_ID,
        conversationId: CONVERSATION_ID,
        createdAt: 4242,
        payload: {
          type: 'tool_approval',
          action_requests: [
            {
              name: 'bash_tool',
              tool_call_id: 'call-1',
              arguments: { command: 'npm test' },
            },
          ],
          review_configs: [
            {
              action_name: 'bash_tool',
              tool_call_id: 'call-1',
              allowed_decisions: ['approve', 'reject'],
            },
          ],
        },
      };
      mockUseStreamStatus.mockReturnValue({
        ...ACTIVE_STATUS,
        data: {
          ...ACTIVE_STATUS.data,
          status: 'requires_action',
          pendingAction,
          resumeState: {
            ...ACTIVE_STATUS.data.resumeState,
            pendingAction,
          },
        },
      });

      const { jotaiStore } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
      });
      await act(async () => {
        await Promise.resolve();
      });

      expect(jotaiStore.get(pendingApprovalActionFamily(CONVERSATION_ID))).toEqual(pendingAction);
    });

    /** A reloaded forced-temporary run has no conversation row to read yet, so only the
     *  status snapshot knows the run is hidden; a hard-coded `false` would send it into
     *  history caches and request a title the server never creates. */
    it.each([true, false])(
      'rebuilds the submission with the server-recorded temporary state %s',
      async (isTemporary) => {
        const observedSubmissions: Array<TSubmission | null> = [];
        mockUseStreamStatus.mockReturnValue({
          ...ACTIVE_STATUS,
          data: { ...ACTIVE_STATUS.data, isTemporary },
        });

        renderUseResumeOnLoad({
          messages: [buildUserMessage(CONVERSATION_ID)],
          onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
        });
        await act(async () => {
          await Promise.resolve();
        });

        expect(observedSubmissions.at(-1)?.isTemporary).toBe(isTemporary);
      },
    );

    /** A run admitted before the administrator forced ephemeral retention recorded
     *  `isTemporary: false`, but the resume converts it; the rebuilt submission must
     *  already treat it as hidden so it never bumps the chat in the history caches. */
    it('treats a pre-policy run as temporary once retention is forced', async () => {
      mockStartupConfig = { interface: { retentionMode: RetentionMode.EPHEMERAL } };
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue({
        ...ACTIVE_STATUS,
        data: { ...ACTIVE_STATUS.data, isTemporary: false },
      });

      try {
        renderUseResumeOnLoad({
          messages: [buildUserMessage(CONVERSATION_ID)],
          onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
        });
        await act(async () => {
          await Promise.resolve();
        });

        expect(observedSubmissions.at(-1)?.isTemporary).toBe(true);
      } finally {
        mockStartupConfig = undefined;
      }
    });

    /** A status snapshot that lands before the startup config would otherwise be
     *  rebuilt without knowing the retention mode, and the conversation would then
     *  be marked processed so the arriving config could never correct it. */
    it('waits for the startup config before rebuilding the submission', async () => {
      mockStartupConfigSettled = false;
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue({
        ...ACTIVE_STATUS,
        data: { ...ACTIVE_STATUS.data, isTemporary: false },
      });

      try {
        const { rerender } = renderUseResumeOnLoad({
          messages: [buildUserMessage(CONVERSATION_ID)],
          onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
        });
        await act(async () => {
          await Promise.resolve();
        });
        expect(observedSubmissions.filter(Boolean)).toHaveLength(0);

        mockStartupConfig = { interface: { retentionMode: RetentionMode.EPHEMERAL } };
        mockStartupConfigSettled = true;
        rerender();
        await act(async () => {
          await Promise.resolve();
        });

        expect(observedSubmissions.at(-1)?.isTemporary).toBe(true);
      } finally {
        mockStartupConfig = undefined;
        mockStartupConfigSettled = true;
      }
    });

    /** The elapsed indicator's baseline must be the generation's real start:
     *  an attach with no surviving anchor (a reload, or a run another client
     *  started) rebuilds it clock-locally from the server-computed generation
     *  age, subtracted from the moment the status response ARRIVED — so
     *  neither cross-machine clock skew nor a slow history fetch between
     *  receipt and apply can distort the reading. */
    it('anchors the elapsed baseline via the server-computed generation age', async () => {
      const observedStarts: Array<number | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmissionStart: (start) => observedStarts.push(start),
      });
      await act(async () => {
        await Promise.resolve();
      });
      expect(observedStarts[observedStarts.length - 1]).toBeNull();

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      mockUseStreamStatus.mockReturnValue({
        ...ACTIVE_STATUS,
        dataUpdatedAt: 1_000_000,
        data: { ...ACTIVE_STATUS.data, elapsedMs: 30_000 },
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(observedStarts[observedStarts.length - 1]).toBe(1_000_000 - 30_000);
    });

    /** An older server without `elapsedMs` still beats counting from attach:
     *  the raw server start is adopted and the indicator clamps its skew. */
    it('falls back to the server-recorded generation start without elapsedMs', async () => {
      const observedStarts: Array<number | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmissionStart: (start) => observedStarts.push(start),
      });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      mockUseStreamStatus.mockReturnValue(ACTIVE_STATUS);
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(observedStarts[observedStarts.length - 1]).toBe(4242);
    });

    /** A reattach to the run this session already anchored must keep the ask
     *  baseline — the atom deliberately outlives the submission it timed. */
    it('preserves a surviving elapsed baseline over the server-recorded start', async () => {
      const observedStarts: Array<number | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
        submissionStart: 1111,
        onSubmissionStart: (start) => observedStarts.push(start),
      });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      mockUseStreamStatus.mockReturnValue(ACTIVE_STATUS);
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(observedStarts[observedStarts.length - 1]).toBe(1111);
    });

    it('restores an externally started regeneration after history refreshes', async () => {
      const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
      const olderResponse = {
        messageId: 'older-response',
        parentMessageId: rootUser.messageId,
        conversationId: CONVERSATION_ID,
        text: 'Older response',
        isCreatedByUser: false,
      } as TMessage;
      const newerResponse = {
        messageId: 'newer-response',
        parentMessageId: rootUser.messageId,
        conversationId: CONVERSATION_ID,
        text: 'Newer response',
        isCreatedByUser: false,
      } as TMessage;
      const observedSubmissions: Array<TSubmission | null> = [];
      let messages = [rootUser];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender, queryClient } = renderUseResumeOnLoad({
        getMessages: () => messages,
        onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
      });
      await act(async () => {
        await Promise.resolve();
      });

      const invalidate = jest.spyOn(queryClient, 'invalidateQueries').mockResolvedValue(undefined);
      messages = [rootUser, newerResponse, olderResponse];
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      mockUseStreamStatus.mockReturnValue({
        isSuccess: true,
        isFetching: false,
        data: {
          active: true,
          status: 'running',
          createdAt: 4242,
          streamId: CONVERSATION_ID,
          resumeState: {
            aggregatedContent: [{ type: ContentTypes.TEXT, text: 'regenerating' }],
            responseMessageId: `${olderResponse.messageId}_`,
            userMessage: {
              messageId: rootUser.messageId,
              conversationId: CONVERSATION_ID,
            },
          },
        },
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(invalidate).toHaveBeenCalledWith({
        queryKey: [QueryKeys.messages, CONVERSATION_ID],
      });
      const attached = observedSubmissions[observedSubmissions.length - 1];
      expect(attached?.isRegenerate).toBe(true);
      expect(attached?.initialResponse?.messageId).toBe(`${olderResponse.messageId}_`);
      expect(attached?.messages?.map((message) => message.messageId)).toEqual([
        rootUser.messageId,
        newerResponse.messageId,
        olderResponse.messageId,
      ]);
      expect(attached?.regenerateMessages?.map((message) => message.messageId)).toEqual([
        rootUser.messageId,
        newerResponse.messageId,
        olderResponse.messageId,
      ]);
    });

    it('re-arms once per run rather than on every poll of the active list', async () => {
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);
      const { rerender } = renderUseResumeOnLoad({ messages: [] });
      await act(async () => {
        await Promise.resolve();
      });

      /** The job is listed, but the status read that answers the announcement
       *  finds it already finished — a run that ended between the two calls. */
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });
      expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);

      mockUseStreamStatus.mockClear();
      /** The list keeps reporting the same job on its heartbeat. Each poll is a
       *  fresh fetch stamp, so the effect does run — only the elapsed-time gate
       *  stops it from re-reading status every time. */
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 3,
      });
      rerender();
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 4,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).not.toHaveBeenCalledWith(CONVERSATION_ID, true);
    });

    it('forces fresh status and history reads instead of trusting warm caches', async () => {
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);
      const { rerender, queryClient } = renderUseResumeOnLoad({ messages: [] });
      await act(async () => {
        await Promise.resolve();
      });

      const invalidate = jest.spyOn(queryClient, 'invalidateQueries').mockResolvedValue(undefined);
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      /** An inactive status answered inside its `staleTime` is still fresh, so
       *  re-enabling the query would replay "nothing running" and the
       *  announcement would be consumed without ever attaching. */
      expect(invalidate).toHaveBeenCalledWith({
        queryKey: ['streamStatus', CONVERSATION_ID],
      });
      /** History has to be authoritative whichever way the status lands: the
       *  resume submission and `finalHandler` both build on this snapshot. */
      expect(invalidate).toHaveBeenCalledWith({
        queryKey: [QueryKeys.messages, CONVERSATION_ID],
      });
    });

    it('refetches history even when the announced run has already finished', async () => {
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);
      const { rerender, queryClient } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
      });
      await act(async () => {
        await Promise.resolve();
      });

      const invalidate = jest.spyOn(queryClient, 'invalidateQueries').mockResolvedValue(undefined);
      /** Announced, but the run ends before the status read answers. Nothing
       *  attaches — so the refetch is the entire repair, and without it the
       *  turns that other client just completed stay missing here. */
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(observedSubmissions[observedSubmissions.length - 1]).toBeNull();
      expect(invalidate).toHaveBeenCalledWith({
        queryKey: [QueryKeys.messages, CONVERSATION_ID],
      });
    });

    it('answers a second external run that never left the list', async () => {
      const nowSpy = jest.spyOn(Date, 'now');
      let clock = 1_000_000;
      nowSpy.mockImplementation(() => clock);

      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);
      const { rerender } = renderUseResumeOnLoad({ messages: [] });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      mockUseStreamStatus.mockClear();
      /**
       * The first run ended and a second began between two polls of the active
       * list, so the list reads `[conversationId]` the whole time and never
       * shows the gap a latch would need. Only elapsed time distinguishes them.
       */
      clock += ACTIVE_JOB_REARM_INTERVAL_MS + 1;
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 3,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
      nowSpy.mockRestore();
    });

    it('re-arms again for the next run once the previous one leaves the list', async () => {
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);
      const { rerender } = renderUseResumeOnLoad({ messages: [] });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({ data: { activeJobIds: [] }, dataUpdatedAt: 1 });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      mockUseStreamStatus.mockClear();
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
    });

    it('attaches to a continuation when the finished run left its submission installed', async () => {
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      /**
       * The FINAL path never clears the submission atom, so a pane that just
       * finished a run still holds it. When a background tool dispatch (or any
       * server-side continuation) then starts the next generation, that stale
       * bookkeeping is the only thing standing between the announcement and the
       * attachment — and it is not an attachment: nothing is streaming.
       */
      const { rerender } = renderUseResumeOnLoad({
        submission: buildSubmission(CONVERSATION_ID),
        isSubmitting: false,
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
      });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseStreamStatus.mockClear();
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      mockUseStreamStatus.mockReturnValue(ACTIVE_STATUS);
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
      const attached = observedSubmissions[observedSubmissions.length - 1] as
        | (TSubmission & { resumeStreamId?: string })
        | null;
      expect(attached?.resumeStreamId).toBe(CONVERSATION_ID);
    });

    it('leaves a resumed attachment alone before its stream has opened', async () => {
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      /**
       * A resume installs its submission and only reads as submitting once the
       * stream opens, so between those two points a submission exists with
       * `isSubmitting` still false. An announcement landing there must not
       * mistake it for the leftovers of a finished run and tear down the
       * attachment this hook just built. The epoch is stamped first for exactly
       * this reason.
       */
      const { rerender } = renderUseResumeOnLoad({
        submission: buildSubmission(CONVERSATION_ID),
        isSubmitting: false,
        attachedGenerationCreatedAt: 4242,
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
      });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(observedSubmissions[observedSubmissions.length - 1]).not.toBeNull();
    });

    it('leaves a streaming attachment alone when its own run is announced', async () => {
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);
      const { rerender } = renderUseResumeOnLoad({
        submission: buildSubmission(CONVERSATION_ID),
        isSubmitting: true,
        messages: [buildUserMessage(CONVERSATION_ID)],
      });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseStreamStatus.mockClear();
      /** This pane's own run is what the list is reporting. */
      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).not.toHaveBeenCalledWith(CONVERSATION_ID, true);
    });

    it('does not re-arm for a conversation that is not the one being viewed', async () => {
      const observedSubmissions: Array<TSubmission | null> = [];
      mockUseStreamStatus.mockReturnValue(INACTIVE_STATUS);

      const { rerender } = renderUseResumeOnLoad({
        messages: [buildUserMessage(CONVERSATION_ID)],
        onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
      });
      await act(async () => {
        await Promise.resolve();
      });

      mockUseActiveJobs.mockReturnValue({
        data: { activeJobIds: [STALE_CONVERSATION_ID] },
        dataUpdatedAt: 2,
      });
      rerender();
      await act(async () => {
        await Promise.resolve();
      });

      expect(mockUseStreamStatus).toHaveBeenLastCalledWith(CONVERSATION_ID, false);
      expect(observedSubmissions[observedSubmissions.length - 1]).toBeNull();
    });
  });

  it('does not replace a null-conversation submission when stream status matches its resume state', async () => {
    const submission = buildSubmission(null);
    const observedSubmissions: Array<TSubmission | null> = [];
    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: 'stream-1',
        resumeState: {
          aggregatedContent: [],
          responseMessageId: RESPONSE_MESSAGE_ID,
          userMessage: { messageId: USER_MESSAGE_ID },
        },
      },
    });

    renderUseResumeOnLoad({
      submission,
      messages: [],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    expect(mockUseStreamStatus).toHaveBeenCalledWith(CONVERSATION_ID, true);
    expect(observedSubmissions[observedSubmissions.length - 1]).toBe(submission);
  });

  it('restores model spec icon metadata on the resumed assistant placeholder', async () => {
    const observedSubmissions: Array<TSubmission | null> = [];
    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        createdAt: 1234,
        generationProtocolVersion: 2,
        resumeState: {
          runSteps: [],
          aggregatedContent: [{ type: 'text', text: 'Streaming...' }],
          responseMessageId: RESPONSE_MESSAGE_ID,
          conversationId: CONVERSATION_ID,
          sender: 'Spec Agent',
          iconURL: 'https://example.com/spec-icon.png',
          model: 'gpt-4.1',
          userMessage: {
            messageId: USER_MESSAGE_ID,
            parentMessageId: Constants.NO_PARENT,
            conversationId: CONVERSATION_ID,
            text: 'Hello',
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [
        buildUserMessage(CONVERSATION_ID),
        {
          messageId: RESPONSE_MESSAGE_ID,
          parentMessageId: USER_MESSAGE_ID,
          conversationId: CONVERSATION_ID,
          text: '',
          isCreatedByUser: false,
          iconURL: '',
          model: '',
        } as TMessage,
      ],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    expect(observedSubmissions[observedSubmissions.length - 1]?.initialResponse).toEqual(
      expect.objectContaining({
        messageId: RESPONSE_MESSAGE_ID,
        sender: 'Spec Agent',
        iconURL: 'https://example.com/spec-icon.png',
        model: 'gpt-4.1',
      }),
    );
    expect(
      (
        observedSubmissions[observedSubmissions.length - 1] as TSubmission & {
          resumeGenerationCreatedAt?: number;
          resumeGenerationProtocolVersion?: number;
        }
      ).resumeGenerationCreatedAt,
    ).toBe(1234);
    expect(
      (
        observedSubmissions[observedSubmissions.length - 1] as TSubmission & {
          resumeGenerationProtocolVersion?: number;
        }
      ).resumeGenerationProtocolVersion,
    ).toBe(2);
  });

  it('reprocesses the same conversation when a stale attachment hands off to a newer epoch', async () => {
    const observedSubmissions: Array<TSubmission | null> = [];
    const staleSubmission = buildSubmission(CONVERSATION_ID);
    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        generationHandoff: true,
        generationProtocolVersion: 2,
        status: 'running',
        streamId: CONVERSATION_ID,
        createdAt: 2000,
        resumeState: {
          runSteps: [],
          aggregatedContent: [{ type: 'text', text: 'replacement content' }],
          responseMessageId: 'replacement-response',
          conversationId: CONVERSATION_ID,
          userMessage: {
            messageId: 'replacement-user',
            parentMessageId: Constants.NO_PARENT,
            conversationId: CONVERSATION_ID,
            text: 'Replacement prompt',
          },
        },
      },
    });

    const rendered = renderUseResumeOnLoad({
      submission: staleSubmission,
      messages: [buildUserMessage(CONVERSATION_ID)],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      rendered.setSubmission(null);
      await Promise.resolve();
    });

    const replacement = observedSubmissions[observedSubmissions.length - 1] as TSubmission & {
      resumeStreamId?: string;
      resumeGenerationCreatedAt?: number;
    };
    expect(replacement.resumeStreamId).toBe(CONVERSATION_ID);
    expect(replacement.resumeGenerationCreatedAt).toBe(2000);
    expect(replacement.userMessage?.messageId).toBe('replacement-user');

    await act(async () => {
      rendered.setSubmission(null);
      await Promise.resolve();
    });

    const replacementInstalls = observedSubmissions.filter(
      (candidate) =>
        (candidate as (TSubmission & { resumeGenerationCreatedAt?: number }) | null)
          ?.resumeGenerationCreatedAt === 2000,
    );
    expect(replacementInstalls).toHaveLength(1);
    expect(observedSubmissions[observedSubmissions.length - 1]).toBeNull();
  });

  it('strips the paused user/assistant rows from submission.messages (no duplicate on resume)', async () => {
    const observedSubmissions: Array<TSubmission | null> = [];
    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [{ type: 'text', text: 'Streaming...' }],
          responseMessageId: RESPONSE_MESSAGE_ID,
          conversationId: CONVERSATION_ID,
          sender: 'Agent',
          userMessage: {
            messageId: USER_MESSAGE_ID,
            parentMessageId: Constants.NO_PARENT,
            conversationId: CONVERSATION_ID,
            text: 'Hello',
          },
        },
      },
    });

    renderUseResumeOnLoad({
      // The reloaded DB array already holds the paused user row + the partial
      // (unfinished) assistant row under the same ids the resume re-supplies.
      messages: [
        buildUserMessage(CONVERSATION_ID),
        {
          messageId: RESPONSE_MESSAGE_ID,
          parentMessageId: USER_MESSAGE_ID,
          conversationId: CONVERSATION_ID,
          text: '',
          isCreatedByUser: false,
          unfinished: true,
        } as TMessage,
      ],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    const submission = observedSubmissions[observedSubmissions.length - 1];
    const ids = (submission?.messages ?? []).map((m) => m.messageId);
    // Stripped from the flat array (re-supplied via the placeholders + final event)...
    expect(ids).not.toContain(USER_MESSAGE_ID);
    expect(ids).not.toContain(RESPONSE_MESSAGE_ID);
    // ...but still carried on the placeholders for re-insertion.
    expect(submission?.userMessage?.messageId).toBe(USER_MESSAGE_ID);
    expect(submission?.initialResponse?.messageId).toBe(RESPONSE_MESSAGE_ID);
  });

  it('prefers the exact active response over an older assistant sibling', async () => {
    const observedSubmissions: Array<TSubmission | null> = [];
    const userMessage = buildUserMessage(CONVERSATION_ID);
    const olderSibling = {
      messageId: 'older-sibling-response',
      parentMessageId: userMessage.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Older sibling',
      isCreatedByUser: false,
    } as TMessage;
    const activeResponse = {
      messageId: 'active-response',
      parentMessageId: userMessage.messageId,
      conversationId: CONVERSATION_ID,
      text: '',
      isCreatedByUser: false,
      unfinished: true,
    } as TMessage;

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [{ type: 'text', text: 'Active branch streaming' }],
          responseMessageId: activeResponse.messageId,
          conversationId: CONVERSATION_ID,
          userMessage: {
            messageId: userMessage.messageId,
            parentMessageId: userMessage.parentMessageId,
            conversationId: CONVERSATION_ID,
            text: userMessage.text,
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [userMessage, olderSibling, activeResponse],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    const submission = observedSubmissions[observedSubmissions.length - 1];
    expect(submission?.initialResponse?.messageId).toBe(activeResponse.messageId);
    expect((submission?.messages ?? []).map((message) => message.messageId)).toEqual([
      olderSibling.messageId,
    ]);
  });

  it('does not claim an older sibling when resume state omits the response ID', async () => {
    const observedSubmissions: Array<TSubmission | null> = [];
    const userMessage = buildUserMessage(CONVERSATION_ID);
    const olderSibling = {
      messageId: 'older-sibling-response',
      parentMessageId: userMessage.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Older sibling',
      isCreatedByUser: false,
    } as TMessage;

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [{ type: 'text', text: 'Active branch streaming' }],
          conversationId: CONVERSATION_ID,
          userMessage: {
            messageId: userMessage.messageId,
            parentMessageId: userMessage.parentMessageId,
            conversationId: CONVERSATION_ID,
            text: userMessage.text,
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [userMessage, olderSibling],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    const submission = observedSubmissions[observedSubmissions.length - 1];
    expect(submission?.initialResponse?.messageId).toBe(`${userMessage.messageId}_`);
    expect((submission?.messages ?? []).map((message) => message.messageId)).toEqual([
      olderSibling.messageId,
    ]);
  });

  it('restores the branch that owns a pending OAuth resume user message', async () => {
    const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
    const branchOneResponse = {
      messageId: 'branch-one-response',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch one response',
      isCreatedByUser: false,
    } as TMessage;
    const branchOneFollowUp = buildUserMessage(CONVERSATION_ID, 'branch-one-follow-up');
    branchOneFollowUp.parentMessageId = branchOneResponse.messageId;
    const branchOneTail = {
      messageId: 'branch-one-tail',
      parentMessageId: branchOneFollowUp.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch one tail',
      isCreatedByUser: false,
    } as TMessage;
    const branchTwoResponse = {
      messageId: 'branch-two-response',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch two response',
      isCreatedByUser: false,
    } as TMessage;
    const observedSiblingIndexes: number[] = [];

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [],
          replayEvents: [],
          responseMessageId: 'pending-user_',
          conversationId: CONVERSATION_ID,
          userMessage: {
            messageId: 'pending-user',
            parentMessageId: branchOneTail.messageId,
            conversationId: CONVERSATION_ID,
            text: 'Use OAuth tool on branch one',
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [rootUser, branchOneResponse, branchOneFollowUp, branchOneTail, branchTwoResponse],
      siblingIndexParentId: rootUser.messageId,
      onSiblingIndex: (siblingIndex) => observedSiblingIndexes.push(siblingIndex),
    });

    await act(async () => {
      await Promise.resolve();
    });

    expect(observedSiblingIndexes[observedSiblingIndexes.length - 1]).toBe(1);
  });

  /**
   * A manual compaction submits no user turn: the server projects the LEAF it
   * summarizes up to into the job's user-message slot, identity only
   * (`projectCompactionAnchor`). Resuming one must adopt that leaf, not
   * synthesize an empty root-parented USER row over it — the row it names is
   * usually the assistant answer, and rewriting it detaches every turn above it.
   */
  it('resumes a compaction against the anchor it summarizes up to', async () => {
    const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
    const anchor = {
      messageId: 'branch-one-answer',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch one answer',
      isCreatedByUser: false,
    } as TMessage;
    const newerSibling = {
      messageId: 'branch-two-answer',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch two answer',
      isCreatedByUser: false,
    } as TMessage;
    const observedSiblingIndexes: number[] = [];
    const observedSubmissions: Array<TSubmission | null> = [];

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [],
          replayEvents: [],
          responseMessageId: `${anchor.messageId}_`,
          conversationId: CONVERSATION_ID,
          isRegenerate: true,
          userMessage: {
            messageId: anchor.messageId,
            conversationId: CONVERSATION_ID,
            text: '',
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [rootUser, anchor, newerSibling],
      siblingIndexParentId: rootUser.messageId,
      onSiblingIndex: (siblingIndex) => observedSiblingIndexes.push(siblingIndex),
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    const submission = observedSubmissions[observedSubmissions.length - 1];
    /** The slot keeps the anchor's own identity. */
    expect(submission?.userMessage).toEqual(
      expect.objectContaining({
        messageId: anchor.messageId,
        parentMessageId: rootUser.messageId,
        text: anchor.text,
        isCreatedByUser: false,
      }),
    );
    /** ...is marked as the anchored run it is, so no handler writes it as a row, */
    expect(submission?.compact).toBe(true);
    /** ...stays in the history the run replays, */
    expect((submission?.messages ?? []).map((message) => message.messageId)).toEqual([
      rootUser.messageId,
      anchor.messageId,
      newerSibling.messageId,
    ]);
    /** ...and the summary hangs off it. */
    expect(submission?.initialResponse?.parentMessageId).toBe(anchor.messageId);
    /** The compaction runs on the branch it was started from, not the newest. */
    expect(observedSiblingIndexes[observedSiblingIndexes.length - 1]).toBe(1);
  });

  /**
   * Compact runs on whatever leaf the branch ends with and `canCompact` does not
   * restrict that leaf's author, so the anchor is a USER message whenever the
   * branch ends in one (the `compaction-on-user-turn` scenarios cover the
   * rendered form). Recognizing the anchor by "not user-created" saw only the
   * assistant-leaf kind: this one was rebuilt as an ordinary turn, and the sync
   * path then merged the identity-only projection over the stored row, blanking
   * the prompt the user is still looking at.
   */
  it('resumes a compaction anchored on a user leaf', async () => {
    const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
    const answer = {
      messageId: 'answer',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'The long answer',
      isCreatedByUser: false,
    } as TMessage;
    const userLeaf = buildUserMessage(CONVERSATION_ID, 'user-leaf');
    userLeaf.parentMessageId = answer.messageId;
    userLeaf.text = 'Compact this before I continue';
    const observedSubmissions: Array<TSubmission | null> = [];

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [],
          replayEvents: [],
          responseMessageId: `${userLeaf.messageId}_`,
          conversationId: CONVERSATION_ID,
          isRegenerate: true,
          /** `projectCompactionAnchor`: identity only, whoever wrote the leaf. */
          userMessage: {
            messageId: userLeaf.messageId,
            conversationId: CONVERSATION_ID,
            text: '',
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [rootUser, answer, userLeaf],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    const submission = observedSubmissions[observedSubmissions.length - 1];
    /** Marked, so no handler writes the anchor as a row... */
    expect(submission?.compact).toBe(true);
    /** ...and the leaf keeps the prompt the user actually sent. */
    expect(submission?.userMessage).toEqual(
      expect.objectContaining({
        messageId: userLeaf.messageId,
        parentMessageId: answer.messageId,
        text: 'Compact this before I continue',
        isCreatedByUser: true,
      }),
    );
    expect(submission?.initialResponse?.parentMessageId).toBe(userLeaf.messageId);
    expect((submission?.messages ?? []).map((message) => message.messageId)).toEqual([
      rootUser.messageId,
      answer.messageId,
      userLeaf.messageId,
    ]);
  });

  it('restores a compacting branch from the anchor when no response id is published yet', async () => {
    const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
    const anchor = {
      messageId: 'branch-one-answer',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch one answer',
      isCreatedByUser: false,
    } as TMessage;
    const newerSibling = {
      messageId: 'branch-two-answer',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Branch two answer',
      isCreatedByUser: false,
    } as TMessage;
    const observedSiblingIndexes: number[] = [];

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [],
          replayEvents: [],
          conversationId: CONVERSATION_ID,
          isRegenerate: true,
          /** The anchor carries no parent, so it has to name the branch itself. */
          userMessage: {
            messageId: anchor.messageId,
            conversationId: CONVERSATION_ID,
            text: '',
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [rootUser, anchor, newerSibling],
      siblingIndexParentId: rootUser.messageId,
      onSiblingIndex: (siblingIndex) => observedSiblingIndexes.push(siblingIndex),
    });

    await act(async () => {
      await Promise.resolve();
    });

    expect(observedSiblingIndexes[observedSiblingIndexes.length - 1]).toBe(1);
  });

  it('restores the regenerate branch without claiming its older response', async () => {
    const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
    const olderResponse = {
      messageId: 'older-response',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Older response',
      sender: 'Agent One',
      model: 'gpt-5',
      iconURL: 'https://example.com/agent-one.png',
      isCreatedByUser: false,
    } as TMessage;
    const newerResponse = {
      messageId: 'newer-response',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Newer response',
      isCreatedByUser: false,
    } as TMessage;
    const observedSiblingIndexes: number[] = [];
    const observedSubmissions: Array<TSubmission | null> = [];

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [],
          replayEvents: [],
          responseMessageId: `${olderResponse.messageId}_`,
          conversationId: CONVERSATION_ID,
          userMessage: {
            messageId: rootUser.messageId,
            parentMessageId: rootUser.parentMessageId,
            conversationId: CONVERSATION_ID,
            text: rootUser.text,
          },
        },
      },
    });

    renderUseResumeOnLoad({
      // Put the unrelated sibling first: parent-only fallback would select it.
      messages: [rootUser, newerResponse, olderResponse],
      siblingIndexParentId: rootUser.messageId,
      onSiblingIndex: (siblingIndex) => observedSiblingIndexes.push(siblingIndex),
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    expect(observedSiblingIndexes[observedSiblingIndexes.length - 1]).toBe(0);
    const submission = observedSubmissions[observedSubmissions.length - 1];
    expect(submission?.initialResponse?.messageId).toBe(`${olderResponse.messageId}_`);
    expect(submission?.initialResponse).toEqual(
      expect.objectContaining({
        sender: olderResponse.sender,
        model: olderResponse.model,
        iconURL: olderResponse.iconURL,
      }),
    );
    expect(submission?.isRegenerate).toBe(true);
    expect((submission?.messages ?? []).map((message) => message.messageId)).toEqual([
      rootUser.messageId,
      newerResponse.messageId,
      olderResponse.messageId,
    ]);
    expect((submission?.regenerateMessages ?? []).map((message) => message.messageId)).toEqual([
      rootUser.messageId,
      newerResponse.messageId,
      olderResponse.messageId,
    ]);
  });

  it('preserves an exact-ID edited regeneration branch for early-abort rollback', async () => {
    const rootUser = buildUserMessage(CONVERSATION_ID, 'root-user');
    const editedResponse = {
      messageId: 'edited-response',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Original response before the edit',
      isCreatedByUser: false,
    } as TMessage;
    const siblingResponse = {
      messageId: 'sibling-response',
      parentMessageId: rootUser.messageId,
      conversationId: CONVERSATION_ID,
      text: 'Unrelated sibling',
      isCreatedByUser: false,
    } as TMessage;
    const observedSubmissions: Array<TSubmission | null> = [];

    mockUseStreamStatus.mockReturnValue({
      isSuccess: true,
      isFetching: false,
      data: {
        active: true,
        status: 'running',
        streamId: CONVERSATION_ID,
        resumeState: {
          runSteps: [],
          aggregatedContent: [],
          responseMessageId: editedResponse.messageId,
          isRegenerate: true,
          conversationId: CONVERSATION_ID,
          userMessage: {
            messageId: rootUser.messageId,
            parentMessageId: rootUser.parentMessageId,
            conversationId: CONVERSATION_ID,
            text: rootUser.text,
          },
        },
      },
    });

    renderUseResumeOnLoad({
      messages: [rootUser, siblingResponse, editedResponse],
      onSubmission: (currentSubmission) => observedSubmissions.push(currentSubmission),
    });

    await act(async () => {
      await Promise.resolve();
    });

    const submission = observedSubmissions[observedSubmissions.length - 1];
    expect(submission?.isRegenerate).toBe(true);
    expect(submission?.initialResponse?.messageId).toBe(editedResponse.messageId);
    expect(submission?.messages?.map((message) => message.messageId)).toEqual([
      rootUser.messageId,
      siblingResponse.messageId,
    ]);
    expect(submission?.regenerateMessages?.map((message) => message.messageId)).toEqual([
      rootUser.messageId,
      siblingResponse.messageId,
      editedResponse.messageId,
    ]);
  });
});
