import { createContext } from 'react';
import type { Context } from 'react';

/** `bubbles` is the stock transcript: agent turns open, user turns in a bubble at the end.
 *  `cards` draws every turn as a bordered card with its author, user turns included. */
export type MessageLayout = 'bubbles' | 'cards';

export const MessageLayoutContext: Context<MessageLayout> = createContext<MessageLayout>('bubbles');
