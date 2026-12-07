import { useCallback } from 'react';
import { atom, useStore } from 'jotai';
import { atomFamily } from 'jotai/utils';
import type { PrimitiveAtom, WritableAtom } from 'jotai';
import type { SetStateAction } from 'react';
import type { GenerationProtocolVersion } from '../core/protocol';
import type { Family } from './family';

/** A pane flag a binding reads and sets like React state. */
type FlagAtom = WritableAtom<boolean, [SetStateAction<boolean>], void>;

/**
 * Epoch ms baseline for the streaming elapsed indicator at this chat index.
 * Stamped when this session submits a generation (every path through `ask`),
 * cleared by the terminal handlers when that generation ends, and only FILLED
 * (never overwritten) when resume-on-load attaches a run, preferring the
 * server-recorded generation start so a reload reports real elapsed time.
 * The reading therefore survives mid-stream remounts (new-conversation id
 * hydration, navigating away from a still-live run and back) without a later,
 * externally-started generation inheriting a stale baseline. Known residual:
 * a run whose end this pane never observed (left mid-stream, finished
 * elsewhere) leaves its stamp for the next attach at this index to inherit.
 */
export const submissionStartFamily: (index: string | number) => PrimitiveAtom<number | null> =
  atomFamily((_index: string | number) => atom<number | null>(null));

/** Whether the pane at this index shows its Stop control. */
export const showStopButtonByIndex: (index: string | number) => PrimitiveAtom<boolean> = atomFamily(
  (_index: string | number) => atom<boolean>(false),
);

/** Whether the pane at this index has stopped following the stream to the bottom. */
export const abortScrollFamily: (index: string | number) => FlagAtom = atomFamily(
  (_index: string | number): FlagAtom => {
    const valueAtom = atom<boolean>(false);
    return atom(
      (get) => get(valueAtom),
      (get, set, update: SetStateAction<boolean>) => {
        const newValue = typeof update === 'function' ? update(get(valueAtom)) : update;
        set(valueAtom, newValue);
      },
    );
  },
);

/** Server generation epoch currently attached for each conversation. Stream
 * ids are conversation-scoped and reused by later turns; every mutation that
 * can affect a live run carries this value as an optimistic concurrency fence. */
export const activeGenerationCreatedAtByConvoId: Family<number | null> = atomFamily(
  (_conversationId: string) => atom<number | null>(null),
);

/** Negotiated behavior contract for the active generation. Missing echoes are
 * legacy by definition, so the safe default is always v1. */
export const activeGenerationProtocolVersionByConvoId: Family<GenerationProtocolVersion> =
  atomFamily((_conversationId: string) => atom<GenerationProtocolVersion>(1));

/**
 * Records the generation epoch a conversation's controls fence against. Conversation ids are
 * reused by successive turns, so with `expected` it only writes while the conversation still
 * holds that epoch. Returns whether it wrote.
 */
export type SetGenerationEpoch = (
  conversationId: string,
  next: number | null,
  expected?: number,
  generationProtocolVersion?: GenerationProtocolVersion,
) => boolean;

export function useSetGenerationEpoch(): SetGenerationEpoch {
  const jotaiStore = useStore();
  return useCallback(
    (
      conversationId: string,
      next: number | null,
      expected?: number,
      generationProtocolVersion: GenerationProtocolVersion = 1,
    ): boolean => {
      const state = activeGenerationCreatedAtByConvoId(conversationId);
      if (expected != null && jotaiStore.get(state) !== expected) {
        return false;
      }
      jotaiStore.set(state, next);
      jotaiStore.set(
        activeGenerationProtocolVersionByConvoId(conversationId),
        next == null ? 1 : generationProtocolVersion,
      );
      return true;
    },
    [jotaiStore],
  );
}
