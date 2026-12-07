import type { ComposerHintState } from '../hint';
import { composeHint } from '../hint';

/** Echoes the key so assertions read against the key, not English copy. */
const localize = ((key: string, options?: Record<string, string | number>) =>
  options ? `${key}:${options[0] ?? options.count}` : key) as Parameters<typeof composeHint>[1];

const baseState: ComposerHintState = {
  hasText: false,
  isSubmitting: false,
  answerModeActive: false,
  uploadingCount: 0,
  enterToSend: true,
  idleActions: { prompts: true, mentions: true, attach: true },
};

const hint = (overrides: Partial<ComposerHintState>, isMac = true) =>
  composeHint({ ...baseState, ...overrides }, localize, isMac).text;

const kindOf = (overrides: Partial<ComposerHintState>) =>
  composeHint({ ...baseState, ...overrides }, localize, true).kind;

describe('composeHint', () => {
  it('shows discovery affordances on an untouched composer', () => {
    expect(hint({})).toBe(
      'com_ui_composer_hint_prompts · com_ui_composer_hint_mentions · com_ui_composer_hint_attach',
    );
  });

  /* The hint is also the textarea's description, so an affordance the
     composer would refuse is named to screen-reader users as if it worked. */
  it('names only the idle affordances that act', () => {
    expect(hint({ idleActions: { prompts: false, mentions: true, attach: true } })).toBe(
      'com_ui_composer_hint_mentions · com_ui_composer_hint_attach',
    );
    expect(hint({ idleActions: { prompts: true, mentions: false, attach: false } })).toBe(
      'com_ui_composer_hint_prompts',
    );
    expect(hint({ idleActions: { prompts: false, mentions: false, attach: false } })).toBe('');
  });

  it('switches to send/newline once there is text', () => {
    expect(hint({ hasText: true })).toBe('com_ui_composer_hint_typing');
  });

  /* The stop button sits beside the composer, so a plain running reply names
     no key; the copy is ambient, shown only to users who keep tips on. */
  it('names no stop key while generating with an empty composer', () => {
    expect(hint({ isSubmitting: true })).toBe('com_ui_composer_hint_running');
    expect(kindOf({ isSubmitting: true })).toBe('tip');
  });

  describe('with Enter bound to a newline', () => {
    it('names the chord as the send key while typing', () => {
      const result = hint({ hasText: true, enterToSend: false });
      expect(result).toContain('⌘⏎');
      expect(result).toContain('com_ui_composer_hint_send');
      expect(result).toContain('com_ui_composer_hint_newline');
      expect(result).not.toContain('com_ui_composer_hint_typing');
    });

    it('names only the newline key once the send binding is cleared', () => {
      const result = composeHint(
        { ...baseState, hasText: true, enterToSend: false },
        localize,
        true,
        { customized: true, display: '' },
      ).text;
      expect(result).toBe('⏎ com_ui_composer_hint_newline');
    });
  });

  describe('kind', () => {
    it('marks the ambient copy as a tip, so a conversation can drop it', () => {
      expect(kindOf({})).toBe('tip');
      expect(kindOf({ hasText: true })).toBe('tip');
    });

    it('marks anything happening right now as state, which always shows', () => {
      expect(kindOf({ uploadingCount: 1 })).toBe('state');
      expect(kindOf({ answerModeActive: true })).toBe('state');
    });
  });

  describe('precedence', () => {
    it('lets a paused question outrank every other state', () => {
      expect(
        hint({
          answerModeActive: true,
          hasText: true,
          isSubmitting: true,
          uploadingCount: 3,
        }),
      ).toBe('com_ui_composer_hint_answer');
    });

    it('reports uploads ahead of the running and typing copy', () => {
      expect(hint({ uploadingCount: 2, isSubmitting: true, hasText: true })).toBe(
        'com_ui_composer_hint_uploading:2',
      );
      /* One file is one file, not "1 file(s)". */
      expect(hint({ uploadingCount: 1, isSubmitting: true, hasText: true })).toBe(
        'com_ui_composer_hint_uploading_one:1',
      );
    });

    it('stops reporting uploads once they settle', () => {
      expect(hint({ uploadingCount: 0, hasText: true })).toBe('com_ui_composer_hint_typing');
    });
  });
});
