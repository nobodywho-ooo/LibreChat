import React from 'react';
import { MemoryRouter } from 'react-router-dom';
import { useAtomValue, getDefaultStore } from 'jotai';
import { RecoilRoot, useSetRecoilState } from 'recoil';
import { useResumeOnLoad } from '@librechat/chat/react';
import { act, renderHook, waitFor } from '@testing-library/react';
import { useChat, resumeRequestsAtom } from '@librechat/chat/react';
import { useChatHelpers, useResumableSSE } from '@librechat/chat/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { Tools, QueryKeys, ContentTypes, EModelEndpoint, request } from 'librechat-data-provider';
import {
  submissionByIndex,
  clearSubmissions,
  activeGenerationCreatedAtByConvoId,
  activeGenerationProtocolVersionByConvoId,
} from '@librechat/chat/react';
import type {
  TSubmission,
  TConversation,
  ChatTransportOptions,
  ChatTransportRequest,
} from 'librechat-data-provider';
import type { MutableSnapshot } from 'recoil';
import type { StreamStatusResponse } from '~/data-provider';
import type { ChatContract } from '~/hooks/Chat/contract';
import type { Transport } from '~/hooks/Chat/contract';
import { ChatSettingsContext, defaultChatSettings } from '~/Providers/ChatSettingsContext';
import { usePaneConversation, usePaneConversationState } from '~/routes/ChatSettings';
import { ChatTransportContext } from '~/Providers/ChatTransportContext';
import { ChatContext, useChatContext } from '~/Providers/ChatContext';
import { startupConfigKey } from '~/data-provider/Endpoints/queries';
import { streamStatusQueryKey } from '~/data-provider/SSE/queries';
import { StreamHostTestProvider } from 'test/streamHost';
import { ChatHostTestProvider } from 'test/chatHost';
import useSSE from '~/hooks/SSE/useSSE';
import store from '~/store';

jest.mock('~/hooks/AuthContext', () => {
  const { createContext } = jest.requireActual('react');
  return {
    AuthContext: createContext(undefined),
    useAuthContext: () => ({ isAuthenticated: true }),
  };
});

type StreamCall = { url: string; options: ChatTransportOptions };

/**
 * A transport that records every request and answers from the test, standing in for the
 * network at the contract boundary. `streams` and `sends` keep each connection's options, so a
 * test can push events through `onEvent` or watch its `signal`.
 */
function createFakeTransport(overrides: Partial<Transport> = {}) {
  const streams: StreamCall[] = [];
  const sends: (ChatTransportRequest & { options: ChatTransportOptions })[] = [];
  const transport: Transport = {
    stream: jest.fn(() => ({
      send: (request, options) => {
        sends.push({ ...request, options });
      },
      reconnectToStream: (request, options) => {
        streams.push({ url: request.url, options });
        return { closed: false };
      },
    })),
    start: jest.fn(async () => ({
      streamId: 'convo-1',
      conversationId: 'convo-1',
      generationCreatedAt: 1000,
    })),
    abort: jest.fn(async () => ({ success: true })),
    abortRun: jest.fn(async () => new Response(null, { status: 204 })),
    ...overrides,
  };
  return { transport, streams, sends };
}

const chatSettings = {
  ...defaultChatSettings,
  usePaneConversation,
  usePaneConversationState,
  auth: { isAuthenticated: true },
};

function createWrapper(
  transport: Transport,
  seed?: (state: MutableSnapshot) => void,
  seedCache?: (queryClient: QueryClient) => void,
) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  /** The composer's user-key check is not gated by `queriesEnabled`; answer it from cache. */
  queryClient.setQueryData([QueryKeys.name, 'agents'], { expiresAt: '' });
  seedCache?.(queryClient);
  return function Wrapper({ children }: { children: React.ReactNode }) {
    return (
      <MemoryRouter>
        <QueryClientProvider client={queryClient}>
          <RecoilRoot
            initializeState={(state) => {
              state.set(store.queriesEnabled, false);
              seed?.(state);
            }}
          >
            <ChatHostTestProvider>
              <StreamHostTestProvider>
                <ChatSettingsContext.Provider value={chatSettings}>
                  <ChatTransportContext.Provider value={transport}>
                    {children}
                  </ChatTransportContext.Provider>
                </ChatSettingsContext.Provider>
              </StreamHostTestProvider>
            </ChatHostTestProvider>
          </RecoilRoot>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

const buildSubmission = (endpoint = 'agents') =>
  ({
    conversation: { conversationId: 'convo-1', endpoint },
    userMessage: {
      messageId: 'msg-1',
      conversationId: 'convo-1',
      text: 'Hello',
      isCreatedByUser: true,
      sender: 'User',
      parentMessageId: '00000000-0000-0000-0000-000000000000',
    },
    messages: [],
    isTemporary: false,
    initialResponse: {
      messageId: 'resp-1',
      conversationId: 'convo-1',
      parentMessageId: 'msg-1',
      text: '',
      isCreatedByUser: false,
      sender: 'Assistant',
    },
    endpointOption: { endpoint },
  }) as unknown as TSubmission;

const buildChatHelpers = () => ({
  setMessages: jest.fn(),
  getMessages: jest.fn(() => []),
  setConversation: jest.fn(),
  setIsSubmitting: jest.fn(),
  newConversation: jest.fn(),
});

/** The host builds the pane's chat contract, as the chat view does. */
function ChatHost({ children }: { children: React.ReactNode }) {
  const helpers: ChatContract = useChatHelpers(0, 'convo-1');
  return <ChatContext.Provider value={helpers}>{children}</ChatContext.Provider>;
}

afterEach(() => {
  clearSubmissions(getDefaultStore());
});

describe('chat transport boundary', () => {
  describe('send (agents)', () => {
    it('starts the turn and attaches to its stream through the host transport', async () => {
      const fake = createFakeTransport();
      const submission = buildSubmission();
      const helpers = buildChatHelpers();
      renderHook(() => useResumableSSE(submission, helpers), {
        wrapper: createWrapper(fake.transport),
      });

      await waitFor(() => expect(fake.streams).toHaveLength(1));
      expect(fake.transport.start).toHaveBeenCalledTimes(1);
      const [request, options] = (fake.transport.start as jest.Mock).mock.calls[0];
      expect(request.server).toBe('/api/agents/chat/agents');
      expect(request.payload).toEqual(expect.objectContaining({ text: 'Hello' }));
      expect(options.signal).toBeInstanceOf(AbortSignal);
      expect(fake.transport.stream).toHaveBeenCalledWith();
      expect(fake.streams[0].url).toContain('/api/conversations/convo-1/generation');
      expect(fake.streams[0].url).toContain('generationCreatedAt=1000');
    });

    it('reports a rejected start as an error message without attaching a stream', async () => {
      const failure = Object.assign(new Error('Bad request'), {
        response: { status: 400, data: { message: 'Bad request' }, headers: {} },
      });
      const fake = createFakeTransport({ start: jest.fn(async () => Promise.reject(failure)) });
      const submission = buildSubmission();
      const helpers = buildChatHelpers();
      renderHook(() => useResumableSSE(submission, helpers), {
        wrapper: createWrapper(fake.transport),
      });

      await waitFor(() => expect(helpers.setIsSubmitting).toHaveBeenCalledWith(false));
      expect(fake.transport.start).toHaveBeenCalledTimes(1);
      expect(fake.streams).toHaveLength(0);
      const written = helpers.setMessages.mock.calls.flatMap(([messages]) => messages);
      expect(written.some((message: { error?: boolean }) => message.error === true)).toBe(true);
    });
  });

  describe('send (assistants)', () => {
    it('streams the turn through the host transport and closes it on unmount', () => {
      const fake = createFakeTransport();
      const submission = buildSubmission('assistants');
      const helpers = buildChatHelpers();
      const { unmount } = renderHook(() => useSSE(submission, helpers), {
        wrapper: createWrapper(fake.transport),
      });

      expect(fake.transport.stream).toHaveBeenCalledWith();
      expect(fake.sends).toHaveLength(1);
      expect(fake.sends[0].server).toBe('/api/assistants/v2/chat');
      expect(fake.sends[0].payload).toEqual(expect.objectContaining({ text: 'Hello' }));
      expect(helpers.setIsSubmitting).toHaveBeenCalledWith(true);

      const { signal } = fake.sends[0].options;
      expect(signal.aborted).toBe(false);
      unmount();
      expect(signal.aborted).toBe(true);
    });

    it('writes a stream error from the transport as an error message', () => {
      const fake = createFakeTransport();
      const submission = buildSubmission('assistants');
      const helpers = buildChatHelpers();
      renderHook(() => useSSE(submission, helpers), { wrapper: createWrapper(fake.transport) });

      act(() => fake.sends[0].options.onEvent({ type: 'error', data: undefined }));

      expect(helpers.setIsSubmitting).toHaveBeenLastCalledWith(false);
      const written = helpers.setMessages.mock.calls.flatMap(([messages]) => messages);
      expect(written.some((message: { error?: boolean }) => message.error === true)).toBe(true);
    });
  });

  describe('abort', () => {
    const seedRun = ({ set }: MutableSnapshot) => {
      set(store.conversationByIndex(0), {
        conversationId: 'convo-1',
        endpoint: 'agents',
      } as TConversation);
      getDefaultStore().set(activeGenerationCreatedAtByConvoId('convo-1'), 1000);
      getDefaultStore().set(activeGenerationProtocolVersionByConvoId('convo-1'), 2);
    };

    it('stops a resumable generation through the host transport', async () => {
      const fake = createFakeTransport();
      const { result } = renderHook(() => useChatHelpers(0), {
        wrapper: createWrapper(fake.transport, seedRun),
      });

      await act(async () => {
        await result.current.stopGenerating();
      });

      expect(fake.transport.abort).toHaveBeenCalledTimes(1);
      expect((fake.transport.abort as jest.Mock).mock.calls[0][0]).toEqual({
        conversationId: 'convo-1',
        generationCreatedAt: 1000,
      });
    });

    it('settles a rejected stop without throwing to the caller', async () => {
      const failure = Object.assign(new Error('Not found'), { response: { status: 404 } });
      const fake = createFakeTransport({ abort: jest.fn(async () => Promise.reject(failure)) });
      const { result } = renderHook(() => useChatHelpers(0), {
        wrapper: createWrapper(fake.transport, seedRun),
      });

      await act(async () => {
        await expect(result.current.stopGenerating()).resolves.toBeUndefined();
      });
      expect(fake.transport.abort).toHaveBeenCalledTimes(1);
    });

    it('stops an Assistants run through the host transport when its stream is cancelled', async () => {
      const fake = createFakeTransport();
      const submission = buildSubmission('assistants');
      const helpers = buildChatHelpers();
      renderHook(() => useSSE(submission, helpers), { wrapper: createWrapper(fake.transport) });

      await act(async () => {
        fake.sends[0].options.onEvent({ type: 'abort' });
      });

      await waitFor(() => expect(fake.transport.abortRun).toHaveBeenCalledTimes(1));
      expect(fake.transport.abortRun).toHaveBeenCalledWith({
        endpoint: 'assistants',
        abortKey: 'convo-1:',
      });
      await waitFor(() => expect(helpers.setIsSubmitting).toHaveBeenLastCalledWith(false));
    });
  });

  describe('resume', () => {
    /** The resume-on-load path and the stream hook a chat view mounts, read through `useChat`. */
    const useResumablePane = () => {
      const helpers = useChatContext();
      useResumeOnLoad('convo-1', helpers.getMessages, 0, true);
      const submission = useAtomValue(submissionByIndex(0));
      useResumableSSE(submission, helpers, false, 0);
      const showConversation = useSetRecoilState(store.conversationByIndex(0));
      return { ...useChat(), showConversation };
    };

    const seedConversation = ({ set }: MutableSnapshot) =>
      set(store.conversationByIndex(0), {
        conversationId: 'convo-1',
        endpoint: 'agents',
      } as TConversation);

    /** Whether the server reports the conversation as generating, as its detail answers. */
    let generating: boolean;
    /** The running turn as a resume's sync frame carries it. */
    const runningResumeState = (): NonNullable<StreamStatusResponse['resumeState']> =>
      ({
        runSteps: [],
        aggregatedContent: [],
        userMessage: {
          messageId: 'msg-1',
          parentMessageId: '00000000-0000-0000-0000-000000000000',
          conversationId: 'convo-1',
          text: 'Hello',
        },
        responseMessageId: 'resp-1',
        conversationId: 'convo-1',
      }) as NonNullable<StreamStatusResponse['resumeState']>;
    let paneQueryClient: QueryClient;
    /** Reads of the pane's stream status, which the conversation detail answers. */
    const statusReads = () =>
      paneQueryClient.getQueryState(streamStatusQueryKey('convo-1'))?.dataUpdateCount ?? 0;
    /** Waits for the mount's status reads to settle and answers how many there were. */
    const settledStatusReads = async () => {
      await waitFor(() => expect(statusReads()).toBeGreaterThan(0));
      await waitFor(() => expect(paneQueryClient.isFetching()).toBe(0));
      return statusReads();
    };

    beforeEach(() => {
      generating = false;
      /** The conversation detail is the server's answer to "is anything running"; the stream
       *  itself comes from the fake transport. */
      jest.spyOn(request, 'get').mockImplementation(async (url: string) =>
        url.includes('/api/conversations/')
          ? {
              conversation: { conversationId: 'convo-1', generating },
              messages: [],
            }
          : [],
      );
    });

    afterEach(() => {
      jest.restoreAllMocks();
    });

    /** Resume waits for the startup config, which decides a rebuilt turn's retention. */
    const seedStartupConfig = (queryClient: QueryClient) => {
      paneQueryClient = queryClient;
      queryClient.setQueryData(startupConfigKey(false), {});
      /** The turn the running generation answers, as history holds it on reload. */
      queryClient.setQueryData([QueryKeys.messages, 'convo-1'], [buildSubmission().userMessage]);
    };

    const renderPane = (
      transport: Transport,
      seed: (snapshot: MutableSnapshot) => void = seedConversation,
    ) => {
      const Wrapper = createWrapper(transport, seed, seedStartupConfig);
      return renderHook(useResumablePane, {
        wrapper: ({ children }) => (
          <Wrapper>
            <ChatHost>{children}</ChatHost>
          </Wrapper>
        ),
      });
    };

    it('reattaches to a running generation through the host transport', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      await settledStatusReads();
      expect(fake.streams).toHaveLength(0);

      generating = true;
      await act(async () => {
        await result.current.resumeStream();
      });

      await waitFor(() => expect(fake.streams).toHaveLength(1));
      expect(fake.transport.stream).toHaveBeenCalledWith();
      expect(fake.streams[0].url).toContain('/api/conversations/convo-1/generation');
      expect(fake.streams[0].url).toContain('resume=true');
      expect(fake.streams[0].url).toMatch(/generationCreatedAt=\d+/);
      expect(fake.transport.start).not.toHaveBeenCalled();
    });

    it('re-reads the status and stays detached when nothing is running', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      const readsBefore = await settledStatusReads();

      await act(async () => {
        await result.current.resumeStream();
      });

      await waitFor(() => expect(statusReads()).toBeGreaterThan(readsBefore));
      expect(fake.streams).toHaveLength(0);
      expect(result.current.status).toBe('ready');
    });

    it('holds a request until the pane has loaded the conversation the route names', async () => {
      const store$ = getDefaultStore();
      const fake = createFakeTransport();
      /** The pane still shows the Assistants conversation it is navigating away from. */
      const { result } = renderPane(fake.transport, ({ set }) =>
        set(store.conversationByIndex(0), {
          conversationId: 'assistants-convo',
          endpoint: 'assistants',
        } as TConversation),
      );
      generating = true;

      await act(async () => {
        await result.current.resumeStream();
      });
      expect([...store$.get(resumeRequestsAtom)]).toEqual(['convo-1']);
      expect(fake.streams).toHaveLength(0);

      act(() =>
        result.current.showConversation({
          conversationId: 'convo-1',
          endpoint: 'agents',
        } as TConversation),
      );

      await waitFor(() => expect(fake.streams).toHaveLength(1));
      expect(fake.streams[0].url).toContain('resume=true');
      expect([...store$.get(resumeRequestsAtom)]).toEqual([]);
    });

    it("answers its own conversation's request and leaves another pane's pending", async () => {
      const store = getDefaultStore();
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      const readsBefore = await settledStatusReads();

      await act(async () => {
        /** Another pane asks in the same tick, before any effect runs. */
        store.set(resumeRequestsAtom, (pending) => new Set(pending).add('convo-2'));
        await result.current.resumeStream();
      });

      await waitFor(() => expect(statusReads()).toBeGreaterThan(readsBefore));
      expect([...store.get(resumeRequestsAtom)]).toEqual(['convo-2']);
      store.set(resumeRequestsAtom, new Set<string>());
    });

    it('resolves a tool part against an attachment streamed mid-run', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      await settledStatusReads();
      /** The run has a memory call whose output reads as a success; its error artifact has not
       *  arrived, and the message cache keeps no attachments until the final. */
      const resumeState = {
        ...runningResumeState(),
        aggregatedContent: [
          {
            type: ContentTypes.TOOL_CALL,
            tool_call: {
              id: 'mem-1',
              type: 'tool_call',
              name: 'set_memory',
              args: '{"key":"k","value":"v"}',
              output: 'Memory set for key "k"',
              progress: 1,
            },
          },
        ],
      } as StreamStatusResponse['resumeState'];
      generating = true;
      await act(async () => {
        await result.current.resumeStream();
      });
      await waitFor(() => expect(fake.streams).toHaveLength(1));
      act(() =>
        fake.streams[0].options.onEvent({
          type: 'sync',
          data: { sync: true, resumeState, pendingEvents: [] },
        }),
      );

      const toolPart = () =>
        result.current.messages.find((message) => message.id === 'resp-1')?.parts[0];
      await waitFor(() => expect(toolPart()).toMatchObject({ state: 'output-available' }));

      act(() =>
        fake.streams[0].options.onEvent({
          type: 'attachment',
          data: {
            messageId: 'resp-1',
            conversationId: 'convo-1',
            toolCallId: 'mem-1',
            type: Tools.memory,
            [Tools.memory]: { type: 'error', key: 'k', value: 'v' },
          },
        }),
      );

      await waitFor(() =>
        expect(toolPart()).toMatchObject({ type: 'tool-set_memory', state: 'output-error' }),
      );
      expect(result.current.status).not.toBe('ready');
    });

    it('reports a reattached stream that fails as an error', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      await settledStatusReads();
      generating = true;
      await act(async () => {
        await result.current.resumeStream();
      });
      await waitFor(() => expect(fake.streams).toHaveLength(1));

      generating = false;
      act(() =>
        fake.streams[0].options.onEvent({ type: 'error', data: { message: 'Generation failed' } }),
      );

      await waitFor(() => expect(result.current.status).toBe('error'));
      expect(result.current.error?.message).toContain('Generation failed');
    });

    it('reports a failure on a stream reattached without resume state', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      await settledStatusReads();
      /** The server reports the job as running without the turn it belongs to. */
      generating = true;
      await act(async () => {
        await result.current.resumeStream();
      });
      await waitFor(() => expect(fake.streams).toHaveLength(1));

      generating = false;
      act(() => fake.streams[0].options.onEvent({ type: 'error', data: { message: 'x' } }));

      await waitFor(() => expect(result.current.status).toBe('error'));
      expect(result.current.error?.message).toContain('x');
    });
  });

  describe('useChat', () => {
    /**
     * A pane as the chat view mounts it: the stream hook for its submissions, with the turn
     * itself driven through `useChat`.
     */
    const usePane = () => {
      const helpers = useChatContext();
      const submission = useAtomValue(submissionByIndex(0));
      useResumableSSE(submission, helpers, false, 0);
      return { chat: useChat(), submission };
    };

    const seedConversation = ({ set }: MutableSnapshot) =>
      set(store.conversationByIndex(0), {
        conversationId: 'convo-1',
        endpoint: 'agents',
      } as TConversation);

    const seedCache = (queryClient: QueryClient) => {
      queryClient.setQueryData(startupConfigKey(false), {});
      queryClient.setQueryData([QueryKeys.messages, 'convo-1'], []);
    };

    beforeEach(() => {
      jest
        .spyOn(request, 'get')
        .mockImplementation(async (url: string) =>
          url.includes('/api/conversations/')
            ? { conversation: { conversationId: 'convo-1', generating: false }, messages: [] }
            : [],
        );
    });

    afterEach(() => {
      jest.restoreAllMocks();
    });

    const renderPane = (transport: Transport) => {
      const Wrapper = createWrapper(transport, seedConversation, seedCache);
      return renderHook(usePane, {
        wrapper: ({ children }) => (
          <Wrapper>
            <ChatHost>{children}</ChatHost>
          </Wrapper>
        ),
      });
    };

    type Pane = ReturnType<typeof renderPane>['result'];

    /** Sends a turn in the AI SDK message shape and waits for its stream to attach. */
    const sendTurn = async (result: Pane, fake: ReturnType<typeof createFakeTransport>) => {
      act(() => {
        result.current.chat.sendMessage({ parts: [{ type: 'text', text: 'Hello' }] });
      });
      await waitFor(() => expect(fake.streams).toHaveLength(1));
      const { submission } = result.current;
      const responseMessageId = submission?.initialResponse?.messageId;
      if (!submission || !responseMessageId) {
        throw new Error('The turn left no submission with a response placeholder');
      }
      return {
        onEvent: fake.streams[0].options.onEvent,
        userMessageId: submission.userMessage.messageId,
        responseMessageId,
      };
    };

    it('sends a turn through the host transport and streams its response into messages', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      expect(result.current.chat.status).toBe('ready');

      const { onEvent, userMessageId, responseMessageId } = await sendTurn(result, fake);

      expect(fake.transport.start).toHaveBeenCalledTimes(1);
      const [startRequest] = (fake.transport.start as jest.Mock).mock.calls[0];
      expect(startRequest.server).toBe('/api/agents/chat/agents');
      expect(startRequest.payload).toEqual(expect.objectContaining({ text: 'Hello' }));
      expect(fake.streams[0].url).toContain('generationCreatedAt=1000');
      expect(result.current.chat.status).toBe('submitted');
      expect(result.current.chat.messages).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            id: userMessageId,
            role: 'user',
            parts: [expect.objectContaining({ type: 'text', text: 'Hello' })],
          }),
        ]),
      );

      act(() =>
        onEvent({
          type: 'created',
          data: {
            created: true,
            message: { messageId: userMessageId, conversationId: 'convo-1', text: 'Hello' },
          },
        }),
      );
      act(() =>
        onEvent({
          type: 'content',
          data: {
            type: ContentTypes.TEXT,
            text: 'Hi there',
            index: 0,
            messageId: responseMessageId,
            conversationId: 'convo-1',
            thread_id: '',
          },
        }),
      );
      await waitFor(() => expect(result.current.chat.status).toBe('streaming'));

      const responseMessage = {
        messageId: responseMessageId,
        conversationId: 'convo-1',
        parentMessageId: userMessageId,
        isCreatedByUser: false,
        sender: 'Assistant',
        text: 'Hi there',
        content: [{ type: ContentTypes.TEXT as const, text: 'Hi there' }],
      };
      await act(async () => {
        await onEvent({
          type: 'final',
          data: {
            final: true,
            conversation: { conversationId: 'convo-1', endpoint: EModelEndpoint.agents },
            requestMessage: { messageId: userMessageId, conversationId: 'convo-1', text: 'Hello' },
            responseMessage,
          },
        });
      });

      await waitFor(() => expect(result.current.chat.status).toBe('ready'));
      expect(result.current.chat.error).toBeUndefined();
      expect(result.current.chat.messages.at(-1)).toEqual(
        expect.objectContaining({
          id: responseMessageId,
          role: 'assistant',
          parts: [expect.objectContaining({ type: 'text', text: 'Hi there' })],
        }),
      );
    });

    it('stops the running turn through the host transport and settles it as ready', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      const { onEvent, userMessageId, responseMessageId } = await sendTurn(result, fake);

      await act(async () => {
        await result.current.chat.stop();
      });

      expect(fake.transport.abort).toHaveBeenCalledTimes(1);
      expect((fake.transport.abort as jest.Mock).mock.calls[0][0]).toEqual({
        conversationId: 'convo-1',
        generationCreatedAt: 1000,
      });
      expect(result.current.chat.status).toBe('submitted');

      /** The server answers the stop with the aborted run's final frame. */
      await act(async () => {
        await onEvent({
          type: 'final',
          data: {
            final: true,
            aborted: true,
            conversation: { conversationId: 'convo-1', endpoint: EModelEndpoint.agents },
            requestMessage: { messageId: userMessageId, conversationId: 'convo-1', text: 'Hello' },
            responseMessage: {
              messageId: responseMessageId,
              conversationId: 'convo-1',
              parentMessageId: userMessageId,
              isCreatedByUser: false,
              text: '',
              unfinished: true,
            },
          },
        });
      });

      await waitFor(() => expect(result.current.chat.status).toBe('ready'));
      expect(result.current.chat.error).toBeUndefined();
      expect(result.current.chat.messages.map((message) => message.id)).toEqual([
        userMessageId,
        responseMessageId,
      ]);
    });

    it('refuses a second send while the turn it started is running', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      await sendTurn(result, fake);

      let sent: false | void = undefined;
      act(() => {
        sent = result.current.chat.sendMessage({ text: 'not now' });
      });
      expect(sent).toBe(false);
      expect(fake.transport.start).toHaveBeenCalledTimes(1);
      expect(result.current.chat.status).toBe('submitted');
      expect(fake.transport.start).toHaveBeenCalledTimes(1);
    });

    it('reports a rejected start as the chat error', async () => {
      const failure = Object.assign(new Error('Bad request'), {
        response: { status: 400, data: { message: 'Bad request' }, headers: {} },
      });
      const fake = createFakeTransport({ start: jest.fn(async () => Promise.reject(failure)) });
      const { result } = renderPane(fake.transport);

      act(() => {
        result.current.chat.sendMessage({ text: 'Hello' });
      });

      await waitFor(() => expect(result.current.chat.status).toBe('error'));
      expect(fake.streams).toHaveLength(0);
      expect(result.current.chat.error).toBeInstanceOf(Error);
      expect(result.current.chat.error?.message).toContain('Bad request');
    });

    it('reports a stream that fails mid-turn as the chat error', async () => {
      const fake = createFakeTransport();
      const { result } = renderPane(fake.transport);
      const { onEvent } = await sendTurn(result, fake);

      act(() => onEvent({ type: 'error', data: { message: 'Generation failed' } }));

      await waitFor(() => expect(result.current.chat.status).toBe('error'));
      expect(result.current.chat.error?.message).toContain('Generation failed');
    });
  });
});
