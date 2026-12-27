import { useCallback, useState } from 'react';
import { useHarnessRuns } from './useHarnessRuns';

/** The run the composer answers: the latest one waiting in this conversation,
 *  unless the user chose to write to the chat instead for that question. */
export function useHarnessReply(conversationId: string | null | undefined) {
  const { runs, answer } = useHarnessRuns(conversationId);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const waiting = [...runs].reverse().find((run) => run.state === 'waiting_for_answer');
  const key = waiting ? `${waiting.id}:${waiting.updatedAt}` : null;
  const target = waiting && key !== dismissed ? waiting : null;
  const dismiss = useCallback(() => setDismissed(key), [key]);
  const submit = useCallback(
    (text: string) => {
      if (!target || !text.trim()) {
        return false;
      }
      answer.mutate({ runId: target.id, text });
      return true;
    },
    [answer, target],
  );
  return { target, dismiss, submit };
}
