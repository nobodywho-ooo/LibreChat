import { useCallback } from 'react';
import { useAtomValue } from 'jotai';
import { Constants, isAssistantsEndpoint } from 'librechat-data-provider';
import type { TConversation } from 'librechat-data-provider';
import type { ChatContract } from './contract';
import {
  activeGenerationCreatedAtByConvoId,
  activeGenerationProtocolVersionByConvoId,
} from '../generation';
import { supportsGenerationProtocolV2 } from '../../core';
import { useClearSubmissions } from '../submission';
import { useAbortCleanup } from './abort';
import { useChatHost } from './host';

/**
 * Stops the pane's generation. A resumable run is aborted through the host's transport, and the
 * stream's own terminal event cleans up the view; an Assistants run, which has its own abort
 * path in the stream handlers, only clears the pane's submissions.
 */
export function useStopGenerating(
  index: number,
  conversation: TConversation | null,
): ChatContract['stopGenerating'] {
  const { conversationId, endpoint, endpointType } = conversation ?? {};
  const host = useChatHost();
  const abortStream = host.useAbortStream();
  const cache = host.useMessageCache();
  const clearAllSubmissions = useClearSubmissions();
  const { captureSubmission, clearSubmissionsUnlessReplaced } = useAbortCleanup(index);
  const activeGenerationCreatedAt = useAtomValue(
    activeGenerationCreatedAtByConvoId(conversationId ?? Constants.NEW_CONVO),
  );
  const activeGenerationProtocolVersion = useAtomValue(
    activeGenerationProtocolVersionByConvoId(conversationId ?? Constants.NEW_CONVO),
  );

  /**
   * Stop generation - for non-assistants endpoints, calls abort endpoint first.
   * The abort endpoint will cause the backend to emit a `done` event with `aborted: true`,
   * which will be handled by the SSE event handler to clean up UI.
   * Assistants endpoint has its own abort mechanism via useEventHandlers.abortConversation.
   */
  return useCallback(async () => {
    const actualEndpoint = endpointType ?? endpoint;
    const isAssistants = isAssistantsEndpoint(actualEndpoint);
    console.log('[useChatHelpers] stopGenerating called', {
      conversationId,
      endpoint,
      endpointType,
      actualEndpoint,
      isAssistants,
    });

    // For non-assistants endpoints (using resumable streams), call abort endpoint first
    if (conversationId && !isAssistants) {
      /** Stop is a generation-scoped mutation. `isSubmitting` becomes true
       * before the start POST returns, so a stale/missing epoch must make this
       * path inert instead of aborting whichever conversation job is current. */
      if (activeGenerationCreatedAt == null) {
        return;
      }
      // The aborted run's final SSE can land (and a new submission start)
      // while the abort response is in flight; the fallback clear below must
      // not tear down that new run.
      const submissionAtAbort = captureSubmission();
      try {
        console.log('[useChatHelpers] Calling abort mutation for:', conversationId);
        const response = await abortStream({
          conversationId,
          ...(activeGenerationCreatedAt != null && {
            generationCreatedAt: activeGenerationCreatedAt,
          }),
        });
        console.log('[useChatHelpers] Abort mutation succeeded');
        const canUseV2AbortResponse =
          activeGenerationProtocolVersion === 2 && supportsGenerationProtocolV2(response);
        /** Conversation-scoped active-job ids cannot be removed optimistically:
         * a newer generation may have started while this response was in flight.
         * Refetch instead so that replacement remains represented. */
        cache.refetchActiveJobs();
        if (
          canUseV2AbortResponse &&
          (response?.settled === true || response?.persistenceFailed === true)
        ) {
          /** Natural completion/error won the terminal CAS, or the process was
           * interrupted without a durable terminal payload. Either way no abort
           * FINAL follows: the terminal event/status owns reconciliation. */
          cache.refetchMessages(conversationId);
          cache.refetchStreamStatus(conversationId);
        }
        /** Otherwise keep the submission attached until FINAL/status reconciles
         * history. Clearing on the ACK can close SSE during terminal
         * authorization and strand the preliminary response as an unsaved
         * follow-up parent. */
      } catch (error) {
        console.error('[useChatHelpers] Abort failed:', error);
        const errorData = (
          error as {
            response?: { data?: { code?: string; generationProtocolVersion?: unknown } };
          } | null
        )?.response?.data;
        const code = errorData?.code;
        if (
          code === 'RUN_REPLACED' &&
          activeGenerationProtocolVersion === 2 &&
          supportsGenerationProtocolV2(errorData)
        ) {
          // This tab targeted an older generation; leave the newer live owner alone.
          cache.refetchActiveJobs();
          clearSubmissionsUnlessReplaced(submissionAtAbort);
          return;
        }
        const status = (error as { response?: { status?: number } } | null | undefined)?.response
          ?.status;
        if (status === 404) {
          // The job is already gone; its terminal frame raced cleanup.
          clearSubmissionsUnlessReplaced(submissionAtAbort);
          return;
        }
        /** A timeout/5xx is an unknown mutation outcome: the job may still be
         * live, or the abort may have committed without its response. Keep the
         * attachment until SSE/status proves a terminal boundary. */
        cache.refetchActiveJobs();
        cache.refetchStreamStatus(conversationId);
      }
    } else {
      // For assistants endpoints, just clear submissions (existing behavior)
      console.log('[useChatHelpers] Assistants endpoint, just clearing submissions');
      clearAllSubmissions();
    }
  }, [
    conversationId,
    endpoint,
    endpointType,
    activeGenerationCreatedAt,
    activeGenerationProtocolVersion,
    abortStream,
    captureSubmission,
    clearSubmissionsUnlessReplaced,
    clearAllSubmissions,
    cache,
  ]);
}
