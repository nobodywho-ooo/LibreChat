import { useCallback } from 'react';
import { documentVisibility } from '@librechat/chat';
import { useSetGenerationEpoch } from '@librechat/chat/react';
import type { ResumableServices, ResumableStreamParams } from '@librechat/chat/react';
import type { ResumableParts } from '@librechat/chat';
import {
  logger,
  applyReasoningLabel,
  applyActivityLabelPart,
  offsetActivityPhaseBoundary,
  findActivityLabelMessageIndex,
  findReasoningLabelMessageIndex,
} from '~/utils';
import { useGetUserBalance, fetchStreamStatus } from '~/data-provider';
import { useChatTransport } from '~/Providers/ChatTransportContext';
import { useChatSettings } from '~/Providers/ChatSettingsContext';
import useResumableEvents from './events';
import useResumableCache from './cache';
import useResumablePane from './pane';

/** How the app's message parts place labels onto a response. */
const resumableParts: ResumableParts = {
  applyActivityLabel: applyActivityLabelPart,
  findActivityLabelTarget: findActivityLabelMessageIndex,
  offsetActivityPhaseBoundary,
  applyReasoningLabel,
  findReasoningLabelTarget: findReasoningLabelMessageIndex,
};

/**
 * The services a pane's resumable stream runs on in this app: its query cache, stream handlers,
 * pane controls, balance refresh and transport. The binding in
 * `@librechat/chat/react` owns the run, the stream id and how a stream re-attaches.
 */
export function useResumableServices({
  run,
  chat,
  runIndex,
  isAddedRequest,
  setStreamId,
}: ResumableStreamParams): () => ResumableServices {
  const { auth, config } = useChatSettings();
  const { isAuthenticated = false } = auth;
  const transport = useChatTransport();
  const { setMessages, getMessages, setConversation, setIsSubmitting, newConversation } = chat;

  const { balanceEnabled = false } = config;
  const balanceQuery = useGetUserBalance({ enabled: isAuthenticated && balanceEnabled });
  const refreshBalance = useCallback(() => {
    balanceEnabled && balanceQuery.refetch();
  }, [balanceEnabled, balanceQuery]);

  const cache = useResumableCache(getMessages, runIndex);
  const setGenerationEpoch = useSetGenerationEpoch();
  const { events, usage } = useResumableEvents({
    run,
    runIndex,
    isAddedRequest,
    chatHelpers: chat,
  });
  const pane = useResumablePane({
    run,
    runIndex,
    isAddedRequest,
    setStreamId,
    refreshBalance,
    setIsSubmitting,
    setConversation,
    newConversation,
    setGenerationEpoch,
  });

  return useCallback(
    (): ResumableServices => ({
      logger,
      visibility: documentVisibility,
      fetchStatus: fetchStreamStatus,
      cache,
      pane,
      events,
      usage,
      messages: { get: getMessages, set: setMessages },
      stream: transport.stream(),
      start: (request, options) => transport.start(request, options),
      exposeDebugControls: import.meta.env.DEV
        ? ({ killNetwork, closeClean }) => {
            // Debug hooks for testing reconnection vs clean close behavior (dev only)
            const debugWindow = window as Window & {
              __killNetwork?: () => void;
              __closeClean?: () => void;
            };
            debugWindow.__killNetwork = killNetwork;
            debugWindow.__closeClean = closeClean;
          }
        : undefined,
      parts: resumableParts,
    }),
    [cache, pane, events, usage, getMessages, setMessages, transport],
  );
}
