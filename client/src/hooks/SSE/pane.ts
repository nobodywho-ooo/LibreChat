import { useMemo } from 'react';
import { v4 } from 'uuid';
import { useStore, useSetAtom } from 'jotai';
import { Constants } from 'librechat-data-provider';
import {
  abortScrollFamily,
  showStopButtonByIndex,
  submissionByIndex,
  pendingApprovalActionFamily,
} from '@librechat/chat/react';
import type { ResumableRun, ResumablePane } from '@librechat/chat';
import type { EventHandlerParams } from './useEventHandlers';
import { clearComposerDrafts } from '~/utils';
import { activeRunFamily } from './atoms';

const replaceNewConversationUrl = (conversationId: string) => {
  if (window.location.pathname !== `/c/${Constants.NEW_CONVO}`) {
    return;
  }

  window.history.replaceState(
    window.history.state,
    '',
    `/c/${conversationId}${window.location.search}`,
  );
};

/** The pane's controls and run bookkeeping as a resumable run drives them. */
export default function useResumablePane({
  runIndex,
  isAddedRequest,
  setStreamId,
  refreshBalance,
  setIsSubmitting,
  setConversation,
  newConversation,
  setGenerationEpoch,
}: Pick<EventHandlerParams, 'setIsSubmitting' | 'setConversation' | 'newConversation'> & {
  run: ResumableRun;
  runIndex: number;
  isAddedRequest: boolean;
  setStreamId: (streamId: string | null) => void;
  refreshBalance: () => void;
  setGenerationEpoch: ResumablePane['setGenerationEpoch'];
}): ResumablePane {
  const jotaiStore = useStore();
  const setActiveRunId = useSetAtom(activeRunFamily(runIndex));
  const setAbortScroll = useSetAtom(abortScrollFamily(runIndex));
  const setSubmission = useSetAtom(submissionByIndex(runIndex));
  const setShowStopButton = useSetAtom(showStopButtonByIndex(runIndex));

  return useMemo<ResumablePane>(
    () => ({
      setIsSubmitting,
      setShowStopButton,
      setSubmission,
      setStreamId,
      setGenerationEpoch,
      setPendingAction: (conversationId, action) =>
        jotaiStore.set(pendingApprovalActionFamily(conversationId), action),
      clearComposerDrafts: (conversationId, options) =>
        clearComposerDrafts(runIndex, conversationId, options),
      setAbortScroll,
      setConversation,
      startNewConversation: newConversation
        ? () => newConversation({ template: { conversationId: String(Constants.NEW_CONVO) } })
        : undefined,
      replaceNewConversationUrl,
      renewActiveRun: () => setActiveRunId(v4()),
      refreshBalance,
      updateConversation: isAddedRequest ? undefined : setConversation,
    }),
    [
      jotaiStore,
      runIndex,
      isAddedRequest,
      setStreamId,
      refreshBalance,
      setIsSubmitting,
      setConversation,
      newConversation,
      setActiveRunId,
      setAbortScroll,
      setSubmission,
      setShowStopButton,
      setGenerationEpoch,
    ],
  );
}
