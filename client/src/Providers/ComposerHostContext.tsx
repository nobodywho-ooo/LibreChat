import type { ComposerHost } from '@librechat/chat/react';
import useComposerBindings from '~/hooks/Input/useComposerBindings';
import CommandList from '~/components/Chat/Input/CommandList';

/** The app's capabilities for the composer controls in `@librechat/chat`. */
export const appComposerHost: ComposerHost = {
  useComposerBindings,
  renderCommandList: (props) => <CommandList {...props} />,
};

export { ComposerHostProvider, useComposerHost } from '@librechat/chat/react';
