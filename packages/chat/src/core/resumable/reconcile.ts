import { Constants } from 'librechat-data-provider';
import type { ChatFinalFrame } from 'librechat-data-provider';
import type { StreamStatusResponse } from './host';
import type { TerminalContext } from './terminal';
import {
  handoffToReplacement,
  clearAttachedGenerationCreatedAt,
  clearPendingApprovalForTerminal,
} from './terminal';
import { supportsGenerationProtocolV2 } from '../protocol';
import { isInitialNewConversation } from './messages';

/** A synthesized lifecycle frame: the run ended without an ordinary final payload. */
export type LifecycleFrame = Pick<
  ChatFinalFrame,
  'reconcileReason' | 'terminalStatus' | 'generationCreatedAt' | 'conversation'
>;

/**
 * Settles a run the server reports through a synthesized lifecycle frame. Such frames carry no
 * response payload, so durable history is reconciled (or the attachment handed to the
 * replacement epoch) instead of passing them to the final handler.
 */
export async function reconcileGenerationLifecycle(
  ctx: TerminalContext,
  event: LifecycleFrame,
): Promise<void> {
  const { sub, host } = ctx;
  const { run, generationCreatedAt } = sub;
  const currentStreamId = sub.streamId;
  if (!sub.isCurrent()) {
    return;
  }
  const reconciliationConvoId =
    event.conversation?.conversationId ??
    sub.submission.conversation?.conversationId ??
    currentStreamId;
  if (
    generationCreatedAt != null &&
    event.generationCreatedAt != null &&
    event.generationCreatedAt !== generationCreatedAt
  ) {
    return;
  }

  if (event.reconcileReason === 'generation_replaced') {
    const handedOff = await handoffToReplacement(ctx, reconciliationConvoId);
    if (!sub.isCurrent()) {
      return;
    }
    if (handedOff) {
      return;
    }
    // Replacement visibility can lag its notification by a round trip.
    // Retry the stale epoch; the fenced HTTP endpoint will return the
    // dedicated replacement response as soon as the new job is visible.
    run.reconnectAttempt = Math.max(run.reconnectAttempt, 1);
    sub.close();
    sub.scheduleReattach(250);
    return;
  }

  run.reconnectAttempt = Math.max(run.reconnectAttempt, 1);
  sub.close();
  host.events.clearStepMaps();
  try {
    /** Force a fetch through the already-registered messages query and
     *  use its returned value. Merely awaiting invalidateQueries and
     *  reading the cache can mistake stale pre-run history for a
     *  successful reconciliation because React Query normally swallows
     *  refetch errors. */
    await host.cache.invalidateMessages(reconciliationConvoId, 'none');
    if (!sub.isCurrent()) {
      return;
    }
    await host.cache.fetchMessages(reconciliationConvoId);
    if (!sub.isCurrent()) {
      return;
    }
  } catch (error) {
    if (!sub.isCurrent()) {
      return;
    }
    host.logger.warn('ResumableSSE', 'Could not refetch synthesized terminal state', {
      conversationId: reconciliationConvoId,
      error,
    });
  }
  try {
    await host.cache.refreshConversation(reconciliationConvoId);
    if (!sub.isCurrent()) {
      return;
    }
    await host.cache.refreshConversationLists();
    if (!sub.isCurrent()) {
      return;
    }
    await host.cache.refreshPinnedConversations();
    if (!sub.isCurrent()) {
      return;
    }
  } catch (error) {
    if (!sub.isCurrent()) {
      return;
    }
    host.logger.warn('ResumableSSE', 'Could not refresh synthesized conversation metadata', {
      conversationId: reconciliationConvoId,
      error,
    });
  }

  let status: StreamStatusResponse | undefined;
  try {
    status = await host.fetchStatus(reconciliationConvoId);
    if (!sub.isCurrent()) {
      return;
    }
  } catch (error) {
    if (!sub.isCurrent()) {
      return;
    }
    host.logger.warn('ResumableSSE', 'Could not inspect synthesized terminal status', {
      conversationId: reconciliationConvoId,
      error,
    });
  }
  if (status != null && !supportsGenerationProtocolV2(status)) {
    /** A v2 control frame cannot be reconciled with a legacy status
     * snapshot (for example during a rolling deploy). Preserve the
     * attachment and retry the exact fenced generation. */
    sub.scheduleReattach(250);
    return;
  }
  if (
    status?.active === true &&
    status.createdAt != null &&
    (generationCreatedAt == null || status.createdAt !== generationCreatedAt)
  ) {
    const handedOff = await handoffToReplacement(ctx, reconciliationConvoId, status);
    if (!sub.isCurrent()) {
      return;
    }
    if (handedOff) {
      return;
    }
  }
  if (
    status?.active === true &&
    (generationCreatedAt == null || status.createdAt === generationCreatedAt)
  ) {
    // Durable state still calls this exact epoch active. Prefer another
    // fenced resume over terminalizing on a racing synthesized frame.
    sub.scheduleReattach(250);
    return;
  }

  host.events.resetLive(sub.liveSubmission());
  host.cache.removeActiveJob(currentStreamId);
  clearAttachedGenerationCreatedAt(ctx);
  clearPendingApprovalForTerminal(ctx, reconciliationConvoId);
  host.pane.clearComposerDrafts(reconciliationConvoId, {
    includeNewChatDraft:
      !reconciliationConvoId ||
      reconciliationConvoId === Constants.NEW_CONVO ||
      run.optimisticStreamIds.has(currentStreamId) ||
      isInitialNewConversation(sub.submission),
  });
  host.pane.setIsSubmitting(false);
  host.pane.setShowStopButton(false);
  host.pane.setSubmission(null);
  host.pane.setStreamId(null);
  run.releaseStream(currentStreamId);
  run.reconnectAttempt = 0;
}
