import { useEffect } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { QueryKeys, apiBaseUrl, dataService } from 'librechat-data-provider';
import { updateConvoInAllQueries } from '~/utils';

type ChatEvent =
  | {
      type:
        | 'conversation_created'
        | 'conversation_deleted'
        | 'generation_started'
        | 'generation_finished'
        | 'harness_changed';
      conversationId: string;
    }
  | { type: 'title_set'; conversationId: string; title: string };

/** Keeps the sidebar, titles and "generating" dots current from the server's per-user event stream. */
export default function useChatEvents(enabled: boolean) {
  const queryClient = useQueryClient();

  useEffect(() => {
    if (!enabled) {
      return;
    }
    const source = new EventSource(`${apiBaseUrl()}/api/events`, { withCredentials: true });
    const refreshGenerations = () =>
      queryClient.invalidateQueries({ queryKey: [QueryKeys.activeJobs] });

    source.onopen = () => {
      void queryClient.invalidateQueries({ queryKey: [QueryKeys.allConversations] });
    };
    source.onmessage = (message: MessageEvent<string>) => {
      let event: ChatEvent;
      try {
        event = JSON.parse(message.data) as ChatEvent;
      } catch {
        return;
      }
      switch (event.type) {
        case 'generation_started':
          dataService.activeGenerations.add(event.conversationId);
          void refreshGenerations();
          break;
        case 'generation_finished':
          dataService.activeGenerations.delete(event.conversationId);
          void refreshGenerations();
          // A turn may have started a harness, which the conversation lists show.
          void queryClient.invalidateQueries({ queryKey: [QueryKeys.allConversations] });
          break;
        case 'harness_changed':
          void queryClient.invalidateQueries({ queryKey: [QueryKeys.allConversations] });
          void queryClient.invalidateQueries({ queryKey: ['harnessRuns', event.conversationId] });
          break;
        case 'title_set':
          updateConvoInAllQueries(queryClient, event.conversationId, (conversation) => ({
            ...conversation,
            title: event.title,
          }));
          break;
        case 'conversation_created':
        case 'conversation_deleted':
          void queryClient.invalidateQueries({ queryKey: [QueryKeys.allConversations] });
          break;
      }
    };
    return () => source.close();
  }, [enabled, queryClient]);
}
