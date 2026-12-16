import { useMutation } from '@tanstack/react-query';
import { apiBaseUrl, Constants, EModelEndpoint, request, Tools } from 'librechat-data-provider';
import type { AbortStreamParams, AbortStreamResponse } from '@librechat/chat/react';
import type { Agents, TEphemeralAgent } from 'librechat-data-provider';
import { useChatTransport } from '~/Providers/ChatTransportContext';
import { postGenerationRequest } from './protocol';

export type { AbortStreamParams, AbortStreamResponse } from '@librechat/chat/react';

/**
 * Abort an ongoing generation stream.
 * The backend will emit a `done` event with `aborted: true` to the SSE stream,
 * allowing the client to handle cleanup via the normal event flow.
 *
 * Can pass either streamId or conversationId - backend will find the job.
 */
export const abortStream = async (params: AbortStreamParams): Promise<AbortStreamResponse> => {
  const conversationId = params.conversationId ?? params.streamId;
  if (conversationId == null) {
    return { success: false } as AbortStreamResponse;
  }
  await request.delete(
    `${apiBaseUrl()}/api/conversations/${encodeURIComponent(conversationId)}/generation`,
  );
  return { success: true, aborted: conversationId } as AbortStreamResponse;
};

type TurnPayload = {
  conversationId?: string | null;
  chatProjectId?: string | null;
  messageId?: string;
  parentMessageId?: string | null;
  text?: string;
  ephemeralAgent?: TEphemeralAgent | null;
};

/** The server offers `execute_code` only in project conversations and drops it elsewhere. */
const selectTools = (ephemeralAgent?: TEphemeralAgent | null): string[] => [
  ...(ephemeralAgent?.web_search === true ? [Tools.web_search] : []),
  ...(ephemeralAgent?.execute_code === true ? [Tools.execute_code] : []),
];

/** Sends the user's message to `POST /api/turns` and answers in the shape the resumable start expects. */
export const startTurn = async (payload: unknown, options?: { signal?: AbortSignal }) => {
  const turn = payload as TurnPayload;
  const conversationId =
    turn.conversationId == null || turn.conversationId === Constants.NEW_CONVO
      ? undefined
      : turn.conversationId;
  const started = await postGenerationRequest<{ conversationId: string }>(
    `${apiBaseUrl()}/api/turns`,
    {
      conversationId,
      messageId: turn.messageId,
      parentMessageId: turn.parentMessageId ?? undefined,
      text: turn.text,
      tools: selectTools(turn.ephemeralAgent),
      projectId: turn.chatProjectId || undefined,
    },
    options,
  );
  return {
    streamId: started.conversationId,
    conversationId: started.conversationId,
    generationCreatedAt: Date.now(),
    status: 'started',
  };
};

/**
 * React Query mutation hook for aborting a generation stream, through the host's transport.
 * Use this when the user explicitly clicks the stop button.
 */
export function useAbortStreamMutation() {
  const transport = useChatTransport();
  return useMutation({
    mutationFn: transport.abort,
  });
}

/**
 * Agent/endpoint selection fields the resume route needs so its shared
 * `buildEndpointOption` middleware can reconstruct the same agent that paused.
 * Mirrors the fields a normal `POST /api/agents/chat` message carries; sourced
 * from the active conversation (and the conversation's ephemeral-agent state).
 */
export interface ResumeAgentFields {
  conversationId: string;
  /** Exact paused generation being resumed. */
  generationCreatedAt: number;
  endpoint?: EModelEndpoint | string | null;
  endpointType?: EModelEndpoint | string | null;
  agent_id?: string | null;
  model?: string | null;
  spec?: string | null;
  /** Ephemeral agents derive instructions from this; re-sent so resume rebuilds the
   *  same graph (and matches the server's request fingerprint). */
  promptPrefix?: string | null;
  ephemeralAgent?: TEphemeralAgent | null;
  isTemporary?: boolean;
}

/** Successful resume ACK. The continuation streams over the existing SSE. */
export interface ResumeResponse {
  generationProtocolVersion?: number;
  streamId: string;
  conversationId: string;
  status: 'resuming';
}

/**
 * Shared base for both resume payloads: the agent selection fields, plus the
 * `endpoint` defaulted to `agents` (the resume route lives under the agents
 * router and `buildEndpointOption` keys off it).
 */
const buildResumeBase = (fields: ResumeAgentFields) => ({
  ...fields,
  endpoint: fields.endpoint ?? EModelEndpoint.agents,
});

export interface SubmitToolApprovalParams extends ResumeAgentFields {
  /** Identifies the paused action; the server 409s a stale/mismatched id. */
  actionId: string;
  /** One entry per paused tool_call_id — the server 400s a partial batch. */
  decisions: Agents.ToolApprovalResolution[];
}

/**
 * Submit a batch of tool-approval decisions to resume a paused generation.
 * POSTs to the shared resume route; the continuation streams over the existing
 * SSE connection (this only fires the POST — it does not open a new stream).
 */
export const submitToolApproval = async (
  params: SubmitToolApprovalParams,
): Promise<ResumeResponse> => {
  const { actionId, decisions, ...fields } = params;
  return postGenerationRequest<ResumeResponse>(`${apiBaseUrl()}/api/agents/chat/resume`, {
    ...buildResumeBase(fields),
    actionId,
    decisions,
  });
};

/**
 * React Query mutation hook for submitting tool-approval decisions.
 * Mirrors {@link useAbortStreamMutation}; the resumed stream arrives on the SSE.
 */
export function useSubmitToolApprovalMutation() {
  return useMutation({
    mutationFn: submitToolApproval,
  });
}

export interface SubmitAskAnswerParams extends ResumeAgentFields {
  actionId: string;
  /** Free-form answer for a legacy single-question pause. */
  answer?: string;
  /** Answers keyed by question id for a batched pause. */
  answers?: Record<string, string>;
}

/**
 * Submit an ask-user-question answer to resume a paused generation.
 * POSTs to the shared resume route; the continuation streams over the existing SSE.
 */
export const submitAskAnswer = async (params: SubmitAskAnswerParams): Promise<ResumeResponse> => {
  const { actionId, answer, answers, ...fields } = params;
  return postGenerationRequest<ResumeResponse>(`${apiBaseUrl()}/api/agents/chat/resume`, {
    ...buildResumeBase(fields),
    actionId,
    ...(answer != null && { answer }),
    ...(answers != null && { answers }),
  });
};

/**
 * React Query mutation hook for submitting an ask-user answer.
 * Mirrors {@link useAbortStreamMutation}; the resumed stream arrives on the SSE.
 */
export function useSubmitAskAnswerMutation() {
  return useMutation({
    mutationFn: submitAskAnswer,
  });
}
