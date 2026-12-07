export type ComposerSubmitRoute = {
  answerMode: { active: boolean; submitText: (text: string) => boolean };
  submitMessage: (data: { text: string }) => false | void;
  reset: () => void;
};

/**
 * One route for every submission that originates in the composer, whether
 * typed, dictated, or bound to a shortcut. Answer mode takes the text for the
 * paused run. `false` means the composer keeps the text, exactly as a refused
 * send does.
 */
export function submitFromComposer(
  route: ComposerSubmitRoute,
  data: { text: string },
): false | void {
  if (route.answerMode.active && route.answerMode.submitText(data.text)) {
    return;
  }
  return route.submitMessage(data);
}
