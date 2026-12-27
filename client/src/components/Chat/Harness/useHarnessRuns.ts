import { useCallback } from 'react';
import { request } from 'librechat-data-provider';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

export type HarnessRunState = 'running' | 'waiting_for_answer' | 'done' | 'failed' | 'cancelled';

export type HarnessMessageKind =
  | 'step'
  | 'question'
  | 'answer'
  | 'finished'
  | 'failed'
  | 'cancelled';

export interface HarnessMessage {
  kind: HarnessMessageKind;
  text: string;
  author: string | null;
  detail: string | null;
  at: string;
}

export interface HarnessRun {
  id: string;
  harness: string;
  projectId: string;
  state: HarnessRunState;
  phase: string;
  progress: number | null;
  question: string | null;
  error: string | null;
  /** files: the outputs that are project files, as paths in the project. */
  result: { summary: string; outputs: string[]; files: string[]; openQuestions: string[] } | null;
  startedBy: string;
  startedAt: string;
  updatedAt: string;
  messages: HarnessMessage[];
}

const REFRESH_MS = 3_000;

export function isHarnessRunActive(state: HarnessRunState) {
  return state === 'running' || state === 'waiting_for_answer';
}

function harnessRunsUrl(conversationId: string) {
  return `/api/conversations/${conversationId}/harness-runs`;
}

/** One list per conversation, shared by the chat entries and the composer. It
 *  refreshes while any run is active, and on demand when a new run shows up in
 *  the transcript before the list knows it. */
export function useHarnessRuns(conversationId: string | null | undefined) {
  const queryClient = useQueryClient();
  const enabled = Boolean(conversationId) && conversationId !== 'new';
  const queryKey = ['harnessRuns', conversationId];
  const { data } = useQuery(
    queryKey,
    () =>
      request
        .get<{ runs: HarnessRun[] }>(harnessRunsUrl(conversationId as string))
        .then((body) => body.runs),
    {
      enabled,
      refetchInterval: (runs) =>
        runs?.some((run) => isHarnessRunActive(run.state)) ? REFRESH_MS : false,
    },
  );
  const refresh = useCallback(
    () => queryClient.invalidateQueries(['harnessRuns', conversationId]),
    [queryClient, conversationId],
  );
  const answer = useMutation(
    ({ runId, text }: { runId: string; text: string }) =>
      request.post(`${harnessRunsUrl(conversationId as string)}/${runId}/answer`, { text }),
    { onSettled: refresh },
  );
  return { runs: data ?? [], refresh, answer };
}
