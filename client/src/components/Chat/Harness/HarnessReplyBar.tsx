import { Reply } from 'lucide-react';
import { useLocalize } from '~/hooks';

export default function HarnessReplyBar({
  harness,
  onWriteToChat,
}: {
  harness: string;
  onWriteToChat: () => void;
}) {
  const localize = useLocalize();
  return (
    <div className="border-border-light bg-surface-secondary mx-4 -mb-3 flex items-center gap-2 rounded-t-2xl border px-3 pt-2 pb-5 text-xs">
      <Reply className="size-3" aria-hidden="true" />
      <span>
        {localize('com_ui_harness_replying_in')}{' '}
        <strong className="font-semibold">{harness}</strong>{' '}
        {localize('com_ui_harness_thread_suffix')}
      </span>
      <button
        type="button"
        className="text-text-secondary hover:text-text-primary ml-auto underline-offset-2 hover:underline"
        onClick={onWriteToChat}
      >
        {localize('com_ui_harness_write_to_chat')}
      </button>
    </div>
  );
}
