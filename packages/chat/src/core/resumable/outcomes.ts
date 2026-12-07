import { Constants } from 'librechat-data-provider';
import type { StartGenerationResult } from './start';
import type { MountContext } from './host';
import { isInitialNewConversation, keepLocalCodeApprovalMode } from './messages';
import { supportsGenerationProtocolV2 } from '../protocol';

export type ReplacedStart = Extract<StartGenerationResult, { status: 'replaced' }>;

/**
 * This POST belongs to an older optimistic submission, while the conversation-scoped stream
 * now belongs to a newer generation. Hands the pane to that generation without ever attaching
 * the older submission to it.
 */
export async function handoffStartToReplacement(
  mount: MountContext,
  replacementStart: ReplacedStart,
): Promise<void> {
  const { run, host, submission, isCurrent } = mount;
  /** This POST belongs to an older optimistic submission, while the
   * conversation-scoped stream id now belongs to a newer generation.
   * Never attach A's submission directly to B. Discover B's
   * authoritative resume snapshot, refresh durable history, then let
   * useResumeOnLoad construct a new epoch-fenced submission. */
  const replacementStatus = await host
    .fetchStatus(replacementStart.conversationId)
    .catch((error) => {
      if (!isCurrent()) {
        return null;
      }
      host.logger.warn('ResumableSSE', 'Could not discover replacement start generation', {
        conversationId: replacementStart.conversationId,
        generationCreatedAt: replacementStart.generationCreatedAt,
        error,
      });
      return null;
    });
  if (!isCurrent()) {
    return;
  }
  if (
    replacementStatus?.active === true &&
    supportsGenerationProtocolV2(replacementStatus) &&
    replacementStatus.streamId === replacementStart.streamId &&
    replacementStatus.createdAt === replacementStart.generationCreatedAt
  ) {
    const startedAsNewConvo = isInitialNewConversation(submission);
    try {
      await host.cache.invalidateMessages(replacementStart.conversationId, 'all');
      if (!isCurrent()) {
        return;
      }
      await host.cache.refreshConversation(replacementStart.conversationId);
      if (!isCurrent()) {
        return;
      }
      await host.cache.refreshConversationLists();
      if (!isCurrent()) {
        return;
      }
      await host.cache.refreshPinnedConversations();
      if (!isCurrent()) {
        return;
      }
    } catch (error) {
      if (!isCurrent()) {
        return;
      }
      host.logger.warn('ResumableSSE', 'Could not refresh replacement generation history', {
        conversationId: replacementStart.conversationId,
        error,
      });
    }
    const authoritativeConversation = host.cache.getConversation(replacementStart.conversationId);
    if (authoritativeConversation?.conversationId === replacementStart.conversationId) {
      const localConversationId = isInitialNewConversation(submission)
        ? Constants.NEW_CONVO
        : replacementStart.conversationId;
      host.pane.setConversation?.((current) =>
        keepLocalCodeApprovalMode(authoritativeConversation, current, localConversationId),
      );
    }
    host.cache.setStreamStatus(replacementStart.conversationId, {
      ...replacementStatus,
      generationHandoff: true,
    });
    host.pane.setGenerationEpoch(
      replacementStart.conversationId,
      replacementStart.generationCreatedAt,
      undefined,
      replacementStart.generationProtocolVersion,
    );
    host.cache.addActiveJob(replacementStart.streamId);
    if (startedAsNewConvo) {
      run.optimisticStreamIds.add(replacementStart.streamId);
      host.pane.setGenerationEpoch(
        Constants.NEW_CONVO,
        replacementStart.generationCreatedAt,
        undefined,
        replacementStart.generationProtocolVersion,
      );
      host.pane.replaceNewConversationUrl(replacementStart.conversationId);
    }
    run.replacementHandoff = true;
    run.submission = null;
    host.pane.setIsSubmitting(true);
    host.pane.setShowStopButton(true);
    host.pane.setSubmission(null);
    return;
  }

  /** The server reported a replacement but its authoritative status
   * could not be confirmed. Drop A without ever attaching it to B;
   * leave history/status invalidated so navigation/reload can recover. */
  host.cache.invalidateStreamStatus(replacementStart.conversationId);
  host.cache.invalidateMessages(replacementStart.conversationId, 'active');
  host.pane.setIsSubmitting(false);
  host.pane.setShowStopButton(false);
  host.pane.setSubmission(null);
}
