import { memo } from 'react';
import { describeProjectDay } from './time';
import { useLocalize } from '~/hooks';

type ProjectChatHeaderProps = {
  title?: string;
  createdAt?: string;
  /** Shown under the title when the chat has no start time yet. */
  note?: string;
};

function ProjectChatHeader({ title, createdAt, note }: ProjectChatHeaderProps) {
  const localize = useLocalize();
  const started = describeProjectDay(createdAt);
  let startedLabel: string | null = note ?? null;
  if (started?.day === 'today') {
    startedLabel = localize('com_ui_project_chat_started_today', { time: started.time });
  } else if (started?.day === 'yesterday') {
    startedLabel = localize('com_ui_project_chat_started_yesterday', { time: started.time });
  } else if (started) {
    startedLabel = localize('com_ui_project_chat_started_on', { date: started.date });
  }

  return (
    <header className="border-border-light bg-presentation flex shrink-0 flex-col border-b px-4 pb-5 md:px-6">
      {/* The pane's visually hidden h1 already names the chat for assistive technology. */}
      <p
        aria-hidden="true"
        className="text-2xl leading-tight font-semibold tracking-tight wrap-anywhere"
      >
        {title || localize('com_ui_new_chat')}
      </p>
      {startedLabel ? <p className="text-text-secondary mt-2 text-xs">{startedLabel}</p> : null}
    </header>
  );
}

export default memo(ProjectChatHeader);
