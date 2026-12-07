import { ContentTypes } from 'librechat-data-provider';
import type { TMessage, TSteerAppliedEvent, TMessageContentParts } from 'librechat-data-provider';

/**
 * Places a subagent's applied steer part at its server-claimed index. Returns the same message
 * when the part is already present (a replayed event), a new message otherwise.
 */
export function applySteerPart(message: TMessage, event: TSteerAppliedEvent): TMessage {
  const { index, part } = event;
  if (typeof index !== 'number' || index < 0 || part == null) {
    return message;
  }
  const content = Array.isArray(message.content) ? message.content : [];
  const existing = content[index] as TMessageContentParts | undefined;
  if (existing?.type === ContentTypes.STEER && existing.steerId === part.steerId) {
    if (existing.files?.length && !part.files?.length) {
      const nextContent = [...content] as TMessageContentParts[];
      nextContent[index] = part as TMessageContentParts;
      return { ...message, content: nextContent };
    }
    return message;
  }
  const nextContent = [...content] as TMessageContentParts[];
  nextContent[index] = part as TMessageContentParts;
  return { ...message, content: nextContent };
}
