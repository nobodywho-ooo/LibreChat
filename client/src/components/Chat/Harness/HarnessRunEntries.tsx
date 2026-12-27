import { useEffect, useMemo } from 'react';
import { ContentTypes } from 'librechat-data-provider';
import type { TMessageContentParts } from 'librechat-data-provider';
import { useHarnessRuns } from './useHarnessRuns';
import HarnessThread from './HarnessThread';
import { cn } from '~/utils';

const RUN_ID = /run ([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/;

function findStartedRunIds(content: Array<TMessageContentParts | undefined> | undefined) {
  const ids: string[] = [];
  for (const part of content ?? []) {
    if (part?.type !== ContentTypes.TOOL_CALL) {
      continue;
    }
    const call = part[ContentTypes.TOOL_CALL] as { name?: string; output?: unknown } | undefined;
    if (call?.name !== 'start_harness' || typeof call.output !== 'string') {
      continue;
    }
    const id = call.output.match(RUN_ID)?.[1];
    if (id) {
      ids.push(id);
    }
  }
  return ids;
}

/** Each harness a message started, as a thread hung under the message, so it stays
 *  in sight however the tool calls above it are folded. */
export default function HarnessRunEntries({
  conversationId,
  content,
  fullWidth,
}: {
  conversationId: string | null | undefined;
  content: Array<TMessageContentParts | undefined> | undefined;
  fullWidth: boolean;
}) {
  const ids = useMemo(() => findStartedRunIds(content), [content]);
  const { runs, refresh } = useHarnessRuns(ids.length > 0 ? conversationId : null);
  const shown = runs.filter((run) => ids.includes(run.id));
  const missing = ids.length > shown.length;
  useEffect(() => {
    if (missing) {
      refresh();
    }
  }, [missing, refresh]);
  if (shown.length === 0) {
    return null;
  }
  // The message row's own column, so the thread lines up under the message box.
  return (
    <div
      className={cn(
        'mx-auto -mt-1 mb-2 w-full sm:px-2',
        fullWidth ? 'max-w-full' : 'md:max-w-3xl xl:max-w-4xl',
      )}
    >
      {shown.map((run) => (
        <HarnessThread key={run.id} run={run} />
      ))}
    </div>
  );
}
