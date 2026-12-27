import { CirclePause } from 'lucide-react';
import { Spinner } from '@librechat/client';
import type { TConversation } from 'librechat-data-provider';
import { useLocalize } from '~/hooks';

/** Whether a harness in the chat is waiting for an answer or still running; nothing otherwise. */
export default function HarnessChatStatus({ conversation }: { conversation: TConversation }) {
  const localize = useLocalize();
  if (conversation.harness === 'waiting_for_answer') {
    return (
      <span className="text-status-warning inline-flex shrink-0 items-center gap-1.5 text-xs">
        <CirclePause className="size-3.5" aria-hidden="true" />
        {localize('com_ui_harness_waiting_for_you')}
      </span>
    );
  }
  if (conversation.harness === 'running') {
    return (
      <span className="text-text-secondary inline-flex shrink-0 items-center gap-1.5 text-xs">
        <Spinner className="h-3.5 w-3.5" aria-hidden="true" />
        {localize('com_ui_harness_running')}
      </span>
    );
  }
  return null;
}
