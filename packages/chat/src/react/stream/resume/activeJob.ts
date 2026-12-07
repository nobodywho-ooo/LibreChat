import { Constants } from 'librechat-data-provider';
import { useStreamHost } from '../host';

/**
 * How long the active-job list keeps polling after it empties, so a run another client starts
 * right after the previous one finished is still noticed.
 */
export const ACTIVE_JOBS_SUCCESSOR_GRACE_MS = 30_000;

/** Whether the active-job list names the conversation on screen. */
export type ActiveJobState = {
  hasActiveJobForThisConvo: boolean;
  /** When the active-job list was last fetched, the heartbeat an announcement re-arms on. */
  activeJobsUpdatedAt: number;
};

/**
 * A run this pane did not start (another tab, another device, a scheduled trigger) announces
 * itself only through the user-scoped active-job list.
 */
export function useActiveJob({
  conversationId,
  resumableEnabled,
}: {
  conversationId: string | undefined;
  resumableEnabled: boolean;
}): ActiveJobState {
  const { data: activeJobsData, dataUpdatedAt: activeJobsUpdatedAt } =
    useStreamHost().useActiveJobs(resumableEnabled);
  const hasActiveJobForThisConvo =
    !!conversationId &&
    conversationId !== Constants.NEW_CONVO &&
    activeJobsData?.activeJobIds?.includes(conversationId) === true;
  return { hasActiveJobForThisConvo, activeJobsUpdatedAt };
}
