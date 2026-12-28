import { memo, useMemo } from 'react';
import { useAtomValue } from 'jotai';
import { useRecoilValue } from 'recoil';
import { useForm } from 'react-hook-form';
import { useParams } from 'react-router-dom';
import { Constants, buildTree } from 'librechat-data-provider';
import { ChatPane, getChatPaneView } from '@librechat/chat/components';
import {
  submissionByIndex,
  ChatSessionProvider,
  useScrollbarGutterSeed,
  AskAnswerHostProvider,
  pendingApprovalActionFamily,
} from '@librechat/chat/react';
import type { TChatProject, TMessage } from 'librechat-data-provider';
import type { CSSProperties, ReactNode } from 'react';
import type { ChatFormValues } from '~/common';
import { AddedChatContext, ChatFormProvider, useChatContext, useFileMapContext } from '~/Providers';
import Footer, { useLandingFooter, useConfiguredFooter } from './Footer';
import ProjectChatHeader from '~/components/Projects/ProjectChatHeader';
import useProjectCrumbs from '~/components/Projects/useProjectCrumbs';
import { useChatSettings } from '~/Providers/ChatSettingsContext';
import ApprovalProvider from './Messages/Content/ApprovalContext';
import PageBarContent from '~/components/PageBar/PageBarContent';
import ConversationStarters from './Input/ConversationStarters';
import { OwnerTextProvider } from './Messages/PrivateText';
import { useAddedResponse, useLocalize } from '~/hooks';
import MessagesView from './Messages/MessagesView';
import ProjectLanding from './ProjectLanding';
import Presentation from './Presentation';
import ChatForm from './Input/ChatForm';
import { TraceSurface } from './Trace';
import Lia from '~/components/Lia';
import Landing from './Landing';
import Header from './Header';
import store from '~/store';

const paperSurface = { '--surface-canvas': 'var(--surface-primary-alt)' } as CSSProperties;

type ChatViewProps = {
  index?: number;
  project?: TChatProject;
  /** The route is loading another conversation, or failed to. */
  routePending?: boolean;
};

function ChatViewPane({
  index = 0,
  project,
  routePending = false,
  conversationId,
  messages,
  isLoading,
}: ChatViewProps & {
  conversationId?: string;
  messages: TMessage[] | null;
  isLoading: boolean;
}) {
  const localize = useLocalize();
  const rootSubmission = useAtomValue(submissionByIndex(index));
  const { saveDrafts } = useChatSettings();
  const enterToSend = useRecoilValue(store.enterToSend);
  const autoSendText = useRecoilValue(store.autoSendText);
  const speechSettingsInitialized = useRecoilValue(store.speechSettingsInitialized);
  const centerFormOnLanding = useRecoilValue(store.centerFormOnLanding);
  const pendingAction = useAtomValue(
    pendingApprovalActionFamily(conversationId ?? Constants.NEW_CONVO),
  );

  /** The welcome screen reserves the message column's scrollbar band before any
   *  column exists to measure it (see the column classes in `ChatPane`). */
  useScrollbarGutterSeed();

  /** A conversation carries a footer only for configured content, and the
   *  composer's clearance has to account for the bar when it does — including
   *  before the config answers, so a cold load does not jump. */
  const configuredFooter = useConfiguredFooter();
  const landingFooter = useLandingFooter();

  const methods = useForm<ChatFormValues>({
    defaultValues: { text: '' },
  });

  const fileMap = useFileMapContext();

  const messagesTree = useMemo(() => {
    const dataTree = buildTree({ messages, fileMap });
    return dataTree?.length === 0 ? null : (dataTree ?? null);
  }, [messages, fileMap]);

  const chat = useChatContext();
  const addedChatHelpers = useAddedResponse();

  const activeConversation =
    chat.conversation?.conversationId === conversationId ? chat.conversation : undefined;
  const activeSubagentThread = activeConversation?.subagentThread;
  /** `project` comes only with a new-chat route scoped to a project. Once the first message is
   *  sent the conversation takes its server id while the route still reads `new`, so it no
   *  longer matches; the route's project keeps the chat under its band until the route moves. */
  const chatProjectId = activeConversation?.chatProjectId || project?._id || undefined;

  const view = getChatPaneView({
    conversationId,
    isLoading,
    hasMessages: messagesTree != null && messagesTree.length > 0,
  });
  const { isLanding: isLandingPage } = view;

  /** The welcome screen carries the full footer unless the deployment turned it
   *  off; otherwise a footer bar renders only for configured content. */
  const isProjectLandingPage = isLandingPage && project != null;
  const fullFooter = isLandingPage && landingFooter && !isProjectLandingPage;
  const footerBelow = fullFooter || configuredFooter;

  const chatFormPlaceholder = isProjectLandingPage
    ? localize('com_ui_project_new_chat_placeholder')
    : undefined;

  // Recoil conversation can lag the route during navigation; only announce a
  // title that belongs to the conversation currently in the URL.
  const conversationTitle = activeConversation?.title?.trim();
  const pageHeading =
    isLandingPage || !conversationTitle ? localize('com_ui_new_chat') : conversationTitle;
  const parentConversationId = activeSubagentThread?.parentConversationId;
  /** Durable child threads are an execution record owned by their parent agent.
   * Human continuation is a separate future fork/promotion flow, never an
   * in-place mutation of this canonical child transcript. */
  const isSubagentThreadReadOnly = activeSubagentThread != null;
  /** Chats live in projects: one from before that rule, outside any project, can be read but
   *  takes no new messages, which the server refuses anyway. */
  const isOutsideProjects =
    activeConversation != null &&
    !isLandingPage &&
    chatProjectId == null &&
    !isSubagentThreadReadOnly;
  let readOnlyNote: string | undefined;
  if (isSubagentThreadReadOnly) {
    readOnlyNote = localize('com_ui_subagent_thread_read_only');
  } else if (isOutsideProjects) {
    readOnlyNote = localize('com_ui_chat_outside_projects_read_only');
  }
  /** A project conversation opens under the project's band and draws its turns as cards on
   *  the paper ground the project workspace uses. */
  const isProjectConversation = chatProjectId != null && !isLandingPage;
  /** A new chat started from a project opens under the same band and ground. */
  const isProjectScreen = isProjectConversation || isProjectLandingPage;
  /** A conversation restored from the route alone may not carry its own creation time. */
  const firstMessageAt = useMemo(
    () =>
      messages?.reduce<string | undefined>(
        (earliest, message) =>
          message.createdAt != null && (earliest == null || message.createdAt < earliest)
            ? message.createdAt
            : earliest,
        undefined,
      ),
    [messages],
  );
  let projectHeader: ReactNode = null;
  if (isProjectConversation) {
    projectHeader = (
      <ProjectChatHeader
        title={conversationTitle}
        createdAt={activeConversation?.createdAt ?? firstMessageAt}
      />
    );
  } else if (isProjectLandingPage) {
    projectHeader = (
      <ProjectChatHeader
        note={localize('com_ui_project_new_chat_visibility', { name: project.name })}
      />
    );
  }
  let bandFooter: ReactNode = null;
  if (isProjectLandingPage) {
    bandFooter = (
      <p className="text-text-secondary px-4 pt-3 text-center text-xs">
        {localize('com_ui_project_new_chat_note')}
      </p>
    );
  } else if (!fullFooter && configuredFooter) {
    bandFooter = <Footer configuredOnly />;
  }
  const projectCrumbs = useProjectCrumbs(chatProjectId);

  return (
    <AskAnswerHostProvider saveDrafts={saveDrafts}>
      <ChatFormProvider {...methods}>
        <AddedChatContext.Provider value={addedChatHelpers}>
          <ApprovalProvider pendingAction={pendingAction}>
            <div className="contents" style={isProjectScreen ? paperSurface : undefined}>
              <Presentation routePending={routePending}>
                <TraceSurface conversationId={conversationId}>
                  <ChatPane
                    index={index}
                    view={view}
                    heading={pageHeading}
                    header={
                      index === 0 ? (
                        <PageBarContent
                          crumbs={
                            chatProjectId ? projectCrumbs : [{ label: localize('com_ui_home') }]
                          }
                          continues={isProjectScreen}
                          joined={isProjectScreen}
                          actions={
                            /* Marks the controls as this pane's, so a pane-scoped shortcut
                               pressed from them acts here. */
                            <div data-chat-pane-portal={index} className="contents">
                              <Header
                                parentConversationId={parentConversationId}
                                readOnly={isSubagentThreadReadOnly}
                              />
                            </div>
                          }
                        />
                      ) : null
                    }
                    badge={projectHeader}
                    messageLayout={isProjectConversation ? 'cards' : 'bubbles'}
                    messages={<MessagesView messagesTree={messagesTree} messages={messages} />}
                    landing={
                      isProjectLandingPage ? (
                        <ProjectLanding name={project.name} />
                      ) : (
                        <Landing centerFormOnLanding={centerFormOnLanding} />
                      )
                    }
                    renderColumn={(column) => (
                      <OwnerTextProvider
                        messages={messages}
                        conversationId={conversationId}
                        isSubmitting={chat.isSubmitting}
                      >
                        {column}
                      </OwnerTextProvider>
                    )}
                    starters={<ConversationStarters />}
                    readOnlyNote={readOnlyNote}
                    composer={
                      <ChatForm
                        index={index}
                        routePending={routePending}
                        placeholder={chatFormPlaceholder}
                        isLandingPage={isLandingPage}
                        enterToSend={enterToSend}
                        autoSendText={autoSendText}
                        speechSettingsInitialized={speechSettingsInitialized}
                        footerBelow={footerBelow}
                        centerFormOnLanding={centerFormOnLanding}
                      />
                    }
                    /* The generic disclaimer and the policy links are the welcome
                         screen's; a deployment's own footer stays with the
                         conversation that always showed it. */
                    bandFooter={bandFooter}
                    footer={fullFooter ? <Footer /> : null}
                    renderMascot={(bandRef) => (
                      <Lia bandRef={bandRef} landing={isLandingPage} submission={rootSubmission} />
                    )}
                  />
                </TraceSurface>
              </Presentation>
            </div>
          </ApprovalProvider>
        </AddedChatContext.Provider>
      </ChatFormProvider>
    </AskAnswerHostProvider>
  );
}

function ChatView(props: ChatViewProps) {
  const { index = 0 } = props;
  const { conversationId } = useParams();

  return (
    <ChatSessionProvider index={index} conversationId={conversationId}>
      {({ messages, isLoading }) => (
        <ChatViewPane
          {...props}
          conversationId={conversationId}
          messages={messages}
          isLoading={isLoading}
        />
      )}
    </ChatSessionProvider>
  );
}

export default memo(ChatView);
