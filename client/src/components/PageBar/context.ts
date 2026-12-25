import { createContext } from 'react';

export type PageCrumb = {
  label: string;
  /** Omitted for the screen itself, the last crumb. */
  to?: string;
};

export const PageBarSlotContext = createContext<HTMLElement | null>(null);
