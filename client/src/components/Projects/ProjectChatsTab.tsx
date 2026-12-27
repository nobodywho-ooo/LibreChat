import { useCallback, useId, useMemo, useState } from 'react';
import { useRecoilValue } from 'recoil';
import * as Ariakit from '@ariakit/react';
import { useNavigate } from 'react-router-dom';
import { ArrowUpDown, Check } from 'lucide-react';
import { useQueryClient } from '@tanstack/react-query';
import { Constants, QueryKeys } from 'librechat-data-provider';
import { Button, DropdownPopup, Skeleton } from '@librechat/client';
import type {
  ConversationListResponse,
  TChatProject,
  TConversation,
} from 'librechat-data-provider';
import { useLocalize, useNavigateToConvo, useNewConvo } from '~/hooks';
import { useConversationsInfiniteQuery } from '~/data-provider';
import HarnessChatStatus from './HarnessChatStatus';
import ProjectActivity from './ProjectActivity';
import ProjectChatList from './ProjectChatList';
import { clearMessagesCache } from '~/utils';
import { formatProjectTime } from './time';
import store from '~/store';

type ChatSortField = 'updatedAt' | 'createdAt';

const LATEST_CHAT_COUNT = 4;

function LatestChatCard({ conversation }: { conversation: TConversation }) {
  const localize = useLocalize();
  const { navigateToConvo } = useNavigateToConvo();
  const when = formatProjectTime(conversation.updatedAt ?? conversation.createdAt, {
    today: localize('com_ui_date_today'),
    yesterday: localize('com_ui_date_yesterday'),
  });

  return (
    <button
      type="button"
      onClick={() => navigateToConvo(conversation)}
      className="border-border-light bg-surface-primary text-text-primary hover:border-border-medium hover:bg-surface-hover focus-visible:ring-text-primary flex h-[104px] min-w-0 flex-col gap-1.5 border p-3 text-start transition-colors focus-visible:ring-2 focus-visible:outline-hidden"
    >
      <span className="line-clamp-2 text-sm font-semibold wrap-anywhere">
        {conversation.title || localize('com_ui_untitled')}
      </span>
      <span className="mt-auto flex items-center justify-between gap-2">
        <span className="text-text-secondary text-2xs">{when}</span>
        <HarnessChatStatus conversation={conversation} />
      </span>
    </button>
  );
}

export default function ProjectChatsTab({ project }: { project: TChatProject }) {
  const localize = useLocalize();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const sortMenuId = useId();
  const [showAll, setShowAll] = useState(false);
  const [sortBy, setSortBy] = useState<ChatSortField>('updatedAt');
  const [isSortMenuOpen, setIsSortMenuOpen] = useState(false);
  const conversation = useRecoilValue(store.conversationByIndex(0));
  const { newConversation } = useNewConvo();

  const { data, fetchNextPage, isFetchingNextPage, isLoading } = useConversationsInfiniteQuery(
    { projectId: project._id, sortBy, sortDirection: 'desc' },
    { staleTime: 30000, cacheTime: 300000 },
  );
  const conversations = useMemo(
    () => data?.pages.flatMap((page) => page.conversations) ?? [],
    [data?.pages],
  );
  const hasNextPage = useMemo(() => {
    const pages = data?.pages;
    if (!pages?.length) {
      return false;
    }
    const lastPage: ConversationListResponse = pages[pages.length - 1];
    return lastPage.nextCursor !== null;
  }, [data?.pages]);

  const conversationTitles = useMemo(
    () =>
      new Map(
        conversations.flatMap((item) =>
          item.conversationId && item.title ? [[item.conversationId, item.title] as const] : [],
        ),
      ),
    [conversations],
  );

  const sortOptions = useMemo(
    () => [
      { value: 'updatedAt' as const, label: localize('com_ui_sort_updated') },
      { value: 'createdAt' as const, label: localize('com_ui_sort_created') },
    ],
    [localize],
  );
  const selectedSortLabel =
    sortOptions.find((option) => option.value === sortBy)?.label ?? localize('com_ui_sort_updated');

  const startProjectChat = useCallback(() => {
    clearMessagesCache(queryClient, conversation?.conversationId);
    queryClient.invalidateQueries([QueryKeys.messages]);
    navigate(`/c/${Constants.NEW_CONVO}?projectId=${encodeURIComponent(project._id)}`);
    newConversation({ template: { chatProjectId: project._id } });
  }, [conversation?.conversationId, navigate, newConversation, project._id, queryClient]);

  const newChatButton = (
    <Button
      type="button"
      variant="submit"
      size="xs"
      onClick={startProjectChat}
      aria-label={localize('com_ui_new_chat_in_project', { name: project.name })}
    >
      {localize('com_ui_new_chat')}
    </Button>
  );

  if (showAll) {
    return (
      <section
        aria-labelledby="project-all-chats"
        className="flex min-h-[26rem] flex-1 flex-col px-4 py-5 md:px-7"
      >
        <div className="mb-2 flex items-center justify-between gap-3">
          <h2 id="project-all-chats" className="flex items-baseline gap-2 text-xs font-semibold">
            {localize('com_ui_project_all_chats')}
            <span className="text-text-secondary font-normal tabular-nums">
              {project.conversationCount}
            </span>
          </h2>
          <div className="flex items-center gap-3">
            <Button type="button" variant="hyperlink" size="bare" onClick={() => setShowAll(false)}>
              <span className="text-2xs">{localize('com_ui_project_show_latest')}</span>
            </Button>
            <DropdownPopup
              portal={true}
              focusLoop={true}
              unmountOnHide={true}
              menuId={sortMenuId}
              isOpen={isSortMenuOpen}
              setIsOpen={setIsSortMenuOpen}
              trigger={
                <Ariakit.MenuButton
                  aria-label={localize('com_ui_sort_chats_by')}
                  className="aria-expanded:bg-surface-hover"
                  render={<Button type="button" variant="ghost" size="xs" />}
                >
                  <ArrowUpDown className="size-3.5" aria-hidden="true" />
                  {selectedSortLabel}
                </Ariakit.MenuButton>
              }
              items={sortOptions.map((option) => ({
                label: option.label,
                ariaChecked: sortBy === option.value,
                icon:
                  sortBy === option.value ? (
                    <Check className="text-text-secondary size-4" aria-hidden="true" />
                  ) : (
                    <span className="size-4" aria-hidden="true" />
                  ),
                onClick: () => setSortBy(option.value),
              }))}
            />
            {newChatButton}
          </div>
        </div>
        <div className="border-border-light bg-surface-primary flex min-h-0 flex-1 flex-col border">
          <ProjectChatList
            conversations={conversations}
            isLoading={isLoading}
            isFetchingNextPage={isFetchingNextPage}
            hasNextPage={hasNextPage}
            sortBy={sortBy}
            emptyLabel={localize('com_ui_no_project_chats')}
            loadMore={() => fetchNextPage()}
          />
        </div>
      </section>
    );
  }

  const latest = conversations.slice(0, LATEST_CHAT_COUNT);

  return (
    <div className="flex flex-1 flex-col gap-4.5 px-4 py-5 md:px-7">
      <section aria-labelledby="project-latest-chats">
        <div className="mb-2 flex items-center justify-between gap-3">
          <h2 id="project-latest-chats" className="text-xs font-semibold">
            {localize('com_ui_project_latest_chats')}
          </h2>
          <div className="flex items-center gap-3">
            {project.conversationCount > 0 ? (
              <Button
                type="button"
                variant="hyperlink"
                size="bare"
                onClick={() => setShowAll(true)}
              >
                <span className="text-2xs">
                  {localize('com_ui_project_all_chats_count', {
                    count: project.conversationCount,
                  })}
                </span>
              </Button>
            ) : null}
            {newChatButton}
          </div>
        </div>
        {isLoading || latest.length > 0 ? (
          <div
            className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 xl:grid-cols-4"
            aria-busy={isLoading}
          >
            {isLoading
              ? Array.from({ length: LATEST_CHAT_COUNT }, (_, index) => (
                  <Skeleton key={index} className="h-[104px] rounded-none" />
                ))
              : latest.map((item) => (
                  <LatestChatCard key={item.conversationId} conversation={item} />
                ))}
          </div>
        ) : (
          <p className="border-border-light bg-surface-primary text-text-secondary border p-4 text-xs">
            {localize('com_ui_no_project_chats')}
          </p>
        )}
      </section>
      <ProjectActivity project={project} conversationTitles={conversationTitles} />
    </div>
  );
}
