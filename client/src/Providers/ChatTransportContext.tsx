import { createContext, useContext } from 'react';
import { createSSETransport } from '@librechat/chat';
import { EndpointURLs } from 'librechat-data-provider';
import type { Transport } from '~/hooks/Chat/contract';
import * as requests from '~/data-provider';

/**
 * The stock transport: SSE for streams, the generation routes for control requests. Members
 * resolve their request functions when called, not when this module loads, because the request
 * hooks in `~/data-provider` read this context and so import this module back.
 */
export const defaultChatTransport: Transport = {
  stream: () => createSSETransport(),
  start: ({ payload }, options) => requests.startTurn(payload, options),
  abort: (params) => requests.abortStream(params),
  abortRun: ({ endpoint, abortKey }) =>
    fetch(`${EndpointURLs[endpoint]}/abort`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ abortKey, endpoint }),
    }),
};

export const ChatTransportContext = createContext<Transport>(defaultChatTransport);

export const useChatTransport = () => useContext(ChatTransportContext);
