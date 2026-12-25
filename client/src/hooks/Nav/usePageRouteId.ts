import { useRecoilValue } from 'recoil';
import { useLocation } from 'react-router-dom';
import { getPageRouteId } from '~/utils/pageRoutes';
import store from '~/store';

const CHAT_ROUTE = /^\/c\/([^/]+)/;

/**
 * The full page the route belongs to, if any. A chat inside a project belongs to the projects
 * page: it shows under the project's own header, so the sidebar keeps to its icon rail there too.
 */
export default function usePageRouteId(): string | undefined {
  const { pathname, search } = useLocation();
  const conversation = useRecoilValue(store.conversationByIndex(0));
  const pageRouteId = getPageRouteId(pathname);
  if (pageRouteId != null) {
    return pageRouteId;
  }
  const routeConversationId = CHAT_ROUTE.exec(pathname)?.[1];
  if (routeConversationId == null) {
    return undefined;
  }
  if (new URLSearchParams(search).get('projectId')) {
    return 'projects';
  }
  /** The stored conversation can still be the previous chat for a render after a navigation. */
  const inProject =
    conversation?.conversationId === routeConversationId &&
    conversation.chatProjectId != null &&
    conversation.chatProjectId !== '';
  return inProject ? 'projects' : undefined;
}
