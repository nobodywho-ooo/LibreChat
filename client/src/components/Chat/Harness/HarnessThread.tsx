import { useState } from 'react';
import { Bot, Check, ChevronDown, CirclePause, Loader2, X } from 'lucide-react';
import type { ReactNode } from 'react';
import type { HarnessRun } from './useHarnessRuns';
import MarkdownLite from '~/components/Chat/Messages/Content/MarkdownLite';
import { isHarnessRunActive } from './useHarnessRuns';
import HarnessFileCard from './HarnessFileCard';
import { useLocalize } from '~/hooks';
import { cn } from '~/utils';

function formatTime(iso: string) {
  return new Date(iso).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
}

function toInitials(name: string) {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((word) => word[0]?.toUpperCase())
    .join('');
}

/** One row of the thread, hung from the line that runs down from the message. */
function Branch({ last, card, children }: { last: boolean; card: boolean; children: ReactNode }) {
  return (
    <li className="relative pt-2">
      <span
        aria-hidden="true"
        className={cn(
          'bg-border-medium absolute top-0 -left-5.5 w-px',
          last && card && 'h-9',
          last && !card && 'h-5.5',
          !last && 'bottom-0',
        )}
      />
      <span
        aria-hidden="true"
        className={cn('bg-border-medium absolute -left-5.5 h-px w-4.5', card ? 'top-9' : 'top-5.5')}
      />
      {children}
    </li>
  );
}

/** The chat's own markdown styling, so tables and headings look as they do in a reply. */
function HarnessMarkdown({ text }: { text: string }) {
  return (
    <div className="markdown prose message-content light w-full max-w-none break-words">
      <MarkdownLite content={text} codeExecution={false} />
    </div>
  );
}

/** A step that says what it found opens on click to show it. */
function StepWithDetail({ icon, text, detail }: { icon: ReactNode; text: string; detail: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="text-text-secondary hover:text-text-primary flex min-h-7 items-center gap-2 text-left text-xs"
      >
        <span className="flex">{icon}</span>
        {text}
        <ChevronDown
          className={cn(
            'size-3 transition-transform motion-reduce:transition-none',
            open && 'rotate-180',
          )}
          aria-hidden="true"
        />
      </button>
      {open && (
        <p className="text-text-secondary m-0 pb-1 pl-5 text-xs whitespace-pre-wrap">{detail}</p>
      )}
    </div>
  );
}

function StepRow({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <div className="text-text-secondary flex min-h-7 items-center gap-2 text-xs">
      <span className="flex">{icon}</span>
      {children}
    </div>
  );
}

function Card({
  avatar,
  name,
  meta,
  status,
  waiting,
  children,
}: {
  avatar: ReactNode;
  name: string;
  meta: string;
  status?: ReactNode;
  waiting?: boolean;
  children: ReactNode;
}) {
  return (
    <div
      className={cn(
        'border-border-light bg-presentation flex gap-3 border px-4 py-3.5 text-sm',
        waiting && 'border-l-status-warning border-l-4',
      )}
    >
      <span
        aria-hidden="true"
        className="bg-surface-tertiary text-text-primary flex size-7 flex-none items-center justify-center text-xs font-medium"
      >
        {avatar}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-center gap-1.5 text-xs">
          <strong className="font-semibold">{name}</strong>
          <span className="text-text-secondary">{meta}</span>
          {status}
        </div>
        <div className="min-w-0">{children}</div>
      </div>
    </div>
  );
}

export default function HarnessThread({ run }: { run: HarnessRun }) {
  const localize = useLocalize();
  const active = isHarnessRunActive(run.state);
  const harnessMeta = (at: string) => localize('com_ui_harness_meta', { time: formatTime(at) });
  const harnessAvatar = <Bot className="size-3.5" />;

  const rows: Array<{ key: string; card: boolean; node: ReactNode }> = run.messages.map(
    (message, index) => {
      const latest = index === run.messages.length - 1;
      const key = `${message.at}-${index}`;
      switch (message.kind) {
        case 'step': {
          const icon =
            latest && run.state === 'running' ? (
              <Loader2
                className="size-3 animate-spin motion-reduce:animate-none"
                aria-hidden="true"
              />
            ) : (
              <Check className="text-status-success size-3" aria-hidden="true" />
            );
          return {
            key,
            card: false,
            node: message.detail ? (
              <StepWithDetail icon={icon} text={message.text} detail={message.detail} />
            ) : (
              <StepRow icon={icon}>{message.text}</StepRow>
            ),
          };
        }
        case 'question': {
          const waiting = latest && run.state === 'waiting_for_answer';
          return {
            key,
            card: true,
            node: (
              <Card
                avatar={harnessAvatar}
                name={run.harness}
                meta={harnessMeta(message.at)}
                waiting={waiting}
                status={
                  waiting ? (
                    <span className="text-status-warning ml-auto inline-flex items-center gap-1.5">
                      <CirclePause className="size-3" aria-hidden="true" />
                      {localize('com_ui_harness_waiting')}
                    </span>
                  ) : undefined
                }
              >
                <HarnessMarkdown text={message.text} />
              </Card>
            ),
          };
        }
        case 'answer': {
          const name = message.author ?? localize('com_ui_assistant');
          return {
            key,
            card: true,
            node: (
              <Card avatar={toInitials(name)} name={name} meta={formatTime(message.at)}>
                <p className="m-0 whitespace-pre-wrap">{message.text}</p>
              </Card>
            ),
          };
        }
        case 'finished':
          return {
            key,
            card: true,
            node: (
              <Card avatar={harnessAvatar} name={run.harness} meta={harnessMeta(message.at)}>
                <HarnessMarkdown text={message.text} />
              </Card>
            ),
          };
        case 'failed':
          return {
            key,
            card: false,
            node: (
              <StepRow icon={<X className="text-status-error size-3" aria-hidden="true" />}>
                <span className="text-status-error py-1.5 font-mono whitespace-pre-wrap">
                  {message.text}
                </span>
              </StepRow>
            ),
          };
        case 'cancelled':
          return {
            key,
            card: false,
            node: (
              <StepRow icon={<X className="size-3" aria-hidden="true" />}>
                {message.author
                  ? localize('com_ui_harness_stopped_by', { name: message.author })
                  : localize('com_ui_cancelled')}
              </StepRow>
            ),
          };
      }
    },
  );

  const finishedAt = run.messages.find((message) => message.kind === 'finished')?.at;
  for (const path of run.result?.files ?? []) {
    rows.push({
      key: `file-${path}`,
      card: true,
      node: (
        <HarnessFileCard
          projectId={run.projectId}
          path={path}
          harness={run.harness}
          time={formatTime(finishedAt ?? run.updatedAt)}
        />
      ),
    });
  }

  if (active && (rows.length === 0 || run.messages.at(-1)?.kind === 'answer')) {
    rows.push({
      key: 'working',
      card: false,
      node: (
        <StepRow
          icon={
            <Loader2
              className="size-3 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          }
        >
          {localize(rows.length === 0 ? 'com_ui_harness_starting' : 'com_ui_harness_continuing', {
            name: run.harness,
          })}
        </StepRow>
      ),
    });
  }

  return (
    <ol
      aria-label={localize('com_ui_harness_thread', { name: run.harness })}
      className="m-0 list-none pl-13"
    >
      {rows.map((row, index) => (
        <Branch key={row.key} last={index === rows.length - 1} card={row.card}>
          {row.node}
        </Branch>
      ))}
    </ol>
  );
}
