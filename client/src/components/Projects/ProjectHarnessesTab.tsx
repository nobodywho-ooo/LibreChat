import { Bot } from 'lucide-react';
import { Spinner } from '@librechat/client';
import { formatDistanceToNow } from 'date-fns';
import type { TChatProject } from 'librechat-data-provider';
import type { ProjectHarness } from './useProjectHarnesses';
import type { TranslationKeys } from '~/hooks';
import { useProjectHarnesses } from './useProjectHarnesses';
import { useLocalize } from '~/hooks';
import { cn } from '~/utils';

const TOOL_LABELS: Record<string, TranslationKeys> = {
  web_search: 'com_ui_harness_tool_web_search',
  run_bash: 'com_ui_harness_tool_code',
  spawn_subagent: 'com_ui_harness_tool_subagents',
};

function LastRun({ run }: { run: ProjectHarness['lastRun'] }) {
  const localize = useLocalize();
  if (!run) {
    return <span className="text-text-secondary">{localize('com_ui_harness_never_run')}</span>;
  }
  const when = formatDistanceToNow(new Date(run.at), { addSuffix: true });
  if (run.state === 'running') {
    return <span className="text-text-secondary">{localize('com_ui_harness_running')}</span>;
  }
  if (run.state === 'waiting_for_answer') {
    return (
      <span className="text-status-warning">{localize('com_ui_harness_waiting_for_you')}</span>
    );
  }
  if (run.state === 'failed') {
    return (
      <span className="text-status-error">{localize('com_ui_harness_failed_when', { when })}</span>
    );
  }
  return (
    <span className="text-text-secondary">{localize('com_ui_harness_last_run', { when })}</span>
  );
}

/** The harnesses this project can run, each with how it starts, what it may use and its last run here. */
export default function ProjectHarnessesTab({ project }: { project: TChatProject }) {
  const localize = useLocalize();
  const { data, isLoading } = useProjectHarnesses(project._id);
  const harnesses = data ?? [];

  return (
    <div className="flex flex-1 flex-col gap-4.5 px-4 py-5 md:px-7">
      <section aria-labelledby="project-harnesses">
        <h2 id="project-harnesses" className="mb-2 flex items-center gap-2 text-xs font-semibold">
          {localize('com_ui_project_tab_harnesses')}
          <span className="text-text-secondary text-3xs font-normal tabular-nums">
            {harnesses.length}
          </span>
        </h2>
        {isLoading ? (
          <div className="flex justify-center py-8">
            <Spinner />
          </div>
        ) : null}
        {!isLoading && harnesses.length === 0 ? (
          <p className="text-text-secondary text-sm">{localize('com_ui_no_harnesses')}</p>
        ) : null}
        {harnesses.length > 0 ? (
          <ul className="border-border-light bg-surface-primary m-0 list-none border p-0">
            {harnesses.map((harness, index) => {
              const tools = harness.tools.map((tool) =>
                TOOL_LABELS[tool] ? localize(TOOL_LABELS[tool]) : tool,
              );
              return (
                <li
                  key={harness.name}
                  className={cn(
                    'flex items-center gap-3 px-4 py-3 text-sm',
                    index > 0 && 'border-border-light border-t',
                  )}
                >
                  <span
                    aria-hidden="true"
                    className="bg-surface-tertiary flex size-8 flex-none items-center justify-center"
                  >
                    <Bot className="size-4" />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block font-semibold">{harness.name}</span>
                    <span className="text-text-secondary line-clamp-2 text-xs">
                      {harness.description}
                    </span>
                    <span className="text-text-secondary mt-0.5 block text-xs">
                      {[localize('com_ui_harness_manual'), ...tools].join(' · ')}
                    </span>
                  </span>
                  <span className="flex-none text-xs">
                    <LastRun run={harness.lastRun} />
                  </span>
                </li>
              );
            })}
          </ul>
        ) : null}
      </section>
    </div>
  );
}
