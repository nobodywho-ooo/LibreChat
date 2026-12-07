import { forwardRef } from 'react';
import { useWatch } from 'react-hook-form';
import { SendButton } from '@librechat/chat/components';
import type { Control } from 'react-hook-form';
import type { ComponentProps } from 'react';
import type { ChatFormValues } from '~/common';

type Watched<P> = Omit<P, 'text'> & { control: Control<ChatFormValues> };

/** The package button takes the text as a value; watching it here keeps a keystroke from
 *  re-rendering more than the button, as it did when the button subscribed itself. */
export const WatchedSendButton = forwardRef<
  HTMLButtonElement,
  Watched<ComponentProps<typeof SendButton>>
>(function WatchedSendButton({ control, ...props }, ref) {
  const text = useWatch({ control, name: 'text' });
  return <SendButton ref={ref} text={text ?? ''} {...props} />;
});
