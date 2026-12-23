import { useState } from 'react';
import { Link } from 'react-router-dom';
import { Button, Spinner } from '@librechat/client';
import type {
  TChatProject,
  TChatProjectRole,
  TProjectAuditEntry,
  TProjectAuditUser,
} from 'librechat-data-provider';
import type { TranslationKeys } from '~/hooks';
import { useProjectAuditLogInfiniteQuery } from '~/data-provider';
import { formatProjectTime } from './time';
import { useLocalize } from '~/hooks';
import { cn } from '~/utils';

type ActivityKind = 'chat' | 'project' | 'people' | 'files';
type ActivityFilter = 'all' | ActivityKind;

const FILTERS: { value: ActivityFilter; label: TranslationKeys }[] = [
  { value: 'all', label: 'com_ui_project_activity_filter_all' },
  { value: 'chat', label: 'com_ui_project_activity_filter_chats' },
  { value: 'project', label: 'com_ui_project_activity_filter_project' },
  { value: 'people', label: 'com_ui_project_activity_filter_people' },
  { value: 'files', label: 'com_ui_project_activity_filter_files' },
];

const KIND_LABELS: Record<ActivityKind, TranslationKeys> = {
  chat: 'com_ui_project_activity_kind_chat',
  project: 'com_ui_project_activity_kind_project',
  people: 'com_ui_project_activity_kind_people',
  files: 'com_ui_project_activity_kind_files',
};

export const PROJECT_ROLE_LABELS: Record<TChatProjectRole, TranslationKeys> = {
  admin: 'com_ui_project_role_admin',
  member: 'com_ui_project_role_member',
  guest: 'com_ui_project_role_guest',
};

export function readInitials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  const initials = parts.length > 1 ? parts[0][0] + parts[parts.length - 1][0] : name.slice(0, 2);
  return initials.toUpperCase();
}

function readKind(entry: TProjectAuditEntry): ActivityKind {
  if (entry.action.startsWith('conversation_')) {
    return 'chat';
  }
  if (entry.action.startsWith('project_member_')) {
    return 'people';
  }
  if (entry.action.startsWith('project_file_')) {
    return 'files';
  }
  return 'project';
}

type ActivityRow = {
  entry: TProjectAuditEntry;
  kind: ActivityKind;
  text: string;
  conversationId?: string;
};

function describeEntry(
  entry: TProjectAuditEntry,
  projectId: string,
  conversationTitles: Map<string, string>,
  localize: ReturnType<typeof useLocalize>,
): Omit<ActivityRow, 'entry' | 'kind'> {
  const nameMember = (member: TProjectAuditUser | null) =>
    member?.name || member?.email || localize('com_ui_project_activity_someone');
  const nameRole = (role: TChatProjectRole) => localize(PROJECT_ROLE_LABELS[role]);

  switch (entry.action) {
    case 'project_created':
      return { text: localize('com_ui_project_activity_created', { name: entry.name }) };
    case 'project_updated':
      return {
        text: entry.changes
          .map((change) => {
            switch (change.field) {
              case 'name':
                return localize('com_ui_project_activity_renamed', {
                  old: change.old,
                  new: change.new,
                });
              case 'description':
                return localize('com_ui_project_activity_description_changed');
              case 'instructions':
                return localize('com_ui_project_activity_instructions_changed');
            }
          })
          .join(', '),
      };
    case 'project_deleted':
      return { text: localize('com_ui_project_activity_deleted', { name: entry.name }) };
    case 'project_member_added':
      return {
        text: localize('com_ui_project_activity_member_added', {
          member: nameMember(entry.member),
          role: nameRole(entry.role),
        }),
      };
    case 'project_member_role_changed':
      return {
        text: localize('com_ui_project_activity_member_role_changed', {
          member: nameMember(entry.member),
          old: nameRole(entry.oldRole),
          new: nameRole(entry.newRole),
        }),
      };
    case 'project_member_removed':
      return {
        text: localize('com_ui_project_activity_member_removed', {
          member: nameMember(entry.member),
        }),
      };
    case 'conversation_created': {
      const title = conversationTitles.get(entry.conversationId);
      return {
        text: title
          ? localize('com_ui_project_activity_chat_started_titled', { title })
          : localize('com_ui_project_activity_chat_started'),
        conversationId: entry.conversationId,
      };
    }
    case 'conversation_renamed':
      return {
        text: localize('com_ui_project_activity_chat_renamed', { title: entry.newTitle }),
        conversationId: entry.conversationId,
      };
    case 'conversation_deleted':
      return {
        text: entry.title
          ? localize('com_ui_project_activity_chat_deleted_titled', { title: entry.title })
          : localize('com_ui_project_activity_chat_deleted'),
      };
    case 'conversation_moved': {
      const movedIn = entry.toProjectId === projectId;
      return {
        text: localize(
          movedIn
            ? 'com_ui_project_activity_chat_moved_in'
            : 'com_ui_project_activity_chat_moved_out',
        ),
        conversationId: movedIn ? entry.conversationId : undefined,
      };
    }
    case 'project_file_uploaded':
      return { text: localize('com_ui_project_activity_file_uploaded', { path: entry.path }) };
    case 'project_file_moved':
      return {
        text: localize('com_ui_project_activity_file_moved', { from: entry.from, to: entry.to }),
      };
    case 'project_file_removed':
      return { text: localize('com_ui_project_activity_file_removed', { path: entry.path }) };
  }
}

export default function ProjectActivity({
  project,
  conversationTitles,
}: {
  project: TChatProject;
  conversationTitles: Map<string, string>;
}) {
  const localize = useLocalize();
  const [filter, setFilter] = useState<ActivityFilter>('all');
  const { data, isLoading, isError, hasNextPage, isFetchingNextPage, fetchNextPage } =
    useProjectAuditLogInfiniteQuery(project._id);
  const timeLabels = {
    today: localize('com_ui_date_today'),
    yesterday: localize('com_ui_date_yesterday'),
  };

  const rows: ActivityRow[] = (data?.pages.flatMap((page) => page.entries) ?? [])
    .filter((entry) => filter === 'all' || readKind(entry) === filter)
    .map((entry) => ({
      entry,
      kind: readKind(entry),
      ...describeEntry(entry, project._id, conversationTitles, localize),
    }));

  return (
    <section aria-labelledby="project-activity" className="flex min-h-0 flex-1 flex-col">
      <div className="mb-2.5 flex flex-wrap items-center gap-1.5">
        <h2 id="project-activity" className="me-2.5 text-xs font-semibold">
          {localize('com_ui_project_activity')}
        </h2>
        {FILTERS.map((option) => (
          <button
            key={option.value}
            type="button"
            aria-pressed={filter === option.value}
            onClick={() => setFilter(option.value)}
            className={cn(
              'border-border-light text-text-primary focus-visible:ring-text-primary text-2xs h-[26px] border px-2.5 transition-colors focus-visible:ring-2 focus-visible:outline-hidden',
              filter === option.value
                ? 'bg-surface-active'
                : 'hover:bg-surface-hover bg-transparent',
            )}
          >
            {localize(option.label)}
          </button>
        ))}
      </div>
      <div className="border-border-light bg-surface-primary flex min-h-0 flex-1 flex-col border">
        {isLoading ? (
          <div className="flex flex-1 items-center justify-center py-10">
            <Spinner className="size-5" />
          </div>
        ) : null}
        {!isLoading && (isError || rows.length === 0) ? (
          <p className="text-text-secondary p-4 text-xs">
            {localize(isError ? 'com_ui_project_activity_error' : 'com_ui_project_activity_empty')}
          </p>
        ) : null}
        {!isLoading && !isError && rows.length > 0 ? (
          <ol className="m-0 list-none p-0">
            {rows.map(({ entry, kind, text, conversationId }) => {
              const actorName = entry.actor?.name || localize('com_ui_project_activity_system');
              return (
                <li
                  key={entry.id}
                  className="border-border-light flex gap-3 border-b px-4 py-3 text-xs last:border-b-0"
                >
                  <span
                    aria-hidden="true"
                    className="bg-surface-tertiary text-3xs flex size-[26px] shrink-0 items-center justify-center font-medium"
                  >
                    {readInitials(actorName)}
                  </span>
                  <div className="flex min-w-0 flex-1 flex-col gap-1">
                    <div className="wrap-anywhere">
                      <strong className="font-semibold">{actorName}</strong> {text}
                    </div>
                    <div className="text-text-secondary text-3xs flex items-center gap-2">
                      <span
                        className={cn(
                          'border-border-light border px-1.5',
                          kind === 'chat' ? 'text-text-secondary' : 'text-text-primary',
                        )}
                      >
                        {localize(KIND_LABELS[kind])}
                      </span>
                      <time dateTime={entry.occurredAt}>
                        {formatProjectTime(entry.occurredAt, timeLabels)}
                      </time>
                    </div>
                  </div>
                  {conversationId ? (
                    <Link
                      to={`/c/${encodeURIComponent(conversationId)}`}
                      className="text-link hover:text-link-hover text-2xs shrink-0 self-center"
                    >
                      {localize('com_ui_project_activity_open_chat')}
                    </Link>
                  ) : null}
                </li>
              );
            })}
          </ol>
        ) : null}
        {hasNextPage ? (
          <div className="border-border-light flex justify-center border-t p-2">
            <Button
              type="button"
              variant="ghost"
              size="xs"
              disabled={isFetchingNextPage}
              onClick={() => fetchNextPage()}
            >
              {isFetchingNextPage ? <Spinner className="size-4" /> : localize('com_ui_load_more')}
            </Button>
          </div>
        ) : null}
      </div>
    </section>
  );
}
