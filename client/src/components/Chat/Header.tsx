import { memo, useMemo } from 'react';
import { useParams } from 'react-router-dom';
import { useIsSubmitting } from '@librechat/chat/react';
import {
  getConfigDefaults,
  Constants,
  PermissionTypes,
  Permissions,
  isForcedTemporaryRetention,
} from 'librechat-data-provider';
import { BackgroundTasksButton } from './BackgroundTasks';
import { TemporaryChatIndicator } from './TemporaryChat';
import { isCodeConversation } from './PullRequest/code';
import { useGetStartupConfig } from '~/data-provider';
import SubagentThreadLink from './SubagentThreadLink';
import { useChatContext } from '~/Providers';
import { useTraceControl } from './Trace';
import { useHasAccess } from '~/hooks';
import { HeaderMenu } from './Menus';

const defaultInterface = getConfigDefaults().interface;

/**
 * The chat's controls in the page bar. Its actions live in the overflow menu; the rest only
 * surface in a state that needs them: a child thread's way back, a temporary chat, running tasks.
 */
function Header({
  parentConversationId,
  readOnly = false,
}: {
  parentConversationId?: string;
  readOnly?: boolean;
}) {
  const { data: startupConfig } = useGetStartupConfig();
  const isSubmitting = useIsSubmitting(0);

  /** Read from the route rather than the context conversation, which still holds the previous
   *  chat for a render after a history or link navigation. An unsaved conversation has no id in
   *  the route yet, so absence counts as new too. */
  const { conversationId: routeConversationId } = useParams();
  const isNewChat = routeConversationId == null || routeConversationId === Constants.NEW_CONVO;
  /** The context conversation can still be the previous chat for a render, so it counts only
   *  once it is the routed one. Only a code conversation can have a pull request. */
  const { conversation } = useChatContext();
  const showPullRequest =
    !isNewChat &&
    parentConversationId == null &&
    conversation?.conversationId === routeConversationId &&
    isCodeConversation(conversation);

  const interfaceConfig = useMemo(
    () => startupConfig?.interface ?? defaultInterface,
    [startupConfig],
  );

  const hasAccessToTemporaryChat = useHasAccess({
    permissionType: PermissionTypes.TEMPORARY_CHAT,
    permission: Permissions.USE,
  });
  /** An administrator-enforced mode is not a role grant, so it is overlaid here rather than
   *  written into the role's stored permissions; the control is read-only either way. */
  const showTemporaryChat =
    hasAccessToTemporaryChat === true || isForcedTemporaryRetention(interfaceConfig.retentionMode);

  /** Child threads are view-only records of their parent's run and have no trace of their own. */
  const trace = useTraceControl({
    conversationId: isNewChat ? null : routeConversationId,
    traceViewer: interfaceConfig.traceViewer,
    isSubmitting,
    enabled: parentConversationId == null,
  });

  return (
    <div className="text-text-primary flex shrink-0 items-center gap-2">
      {parentConversationId != null && (
        <SubagentThreadLink threadId={parentConversationId} labelClassName="hidden lg:inline" />
      )}
      {showTemporaryChat && <TemporaryChatIndicator />}
      {!isNewChat && parentConversationId == null && (
        <BackgroundTasksButton
          key={routeConversationId}
          conversationId={routeConversationId}
          isSubmitting={isSubmitting}
        />
      )}
      <HeaderMenu
        startupConfig={startupConfig}
        trace={trace}
        readOnly={readOnly}
        pullRequestConversationId={showPullRequest ? routeConversationId : undefined}
      />
    </div>
  );
}

const MemoizedHeader = memo(Header);
MemoizedHeader.displayName = 'Header';

export default MemoizedHeader;
