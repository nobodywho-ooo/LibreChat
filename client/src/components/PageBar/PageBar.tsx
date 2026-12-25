import { useState } from 'react';
import type { ReactNode } from 'react';
import OpenSidebar from '~/components/Chat/Menus/OpenSidebar';
import useDrawerViewport from '~/hooks/Nav/useDrawerViewport';
import { PageBarSlotContext } from './context';

/**
 * The bar every screen shares at the top of the pane. It owns only the shell; the screen
 * fills it with `PageBarContent`, which renders inside the screen's own React tree.
 */
export default function PageBar({ children }: { children: ReactNode }) {
  const isSmallScreen = useDrawerViewport();
  const [slot, setSlot] = useState<HTMLElement | null>(null);

  return (
    <PageBarSlotContext.Provider value={slot}>
      <header className="border-border-light bg-presentation text-text-primary relative z-20 flex min-h-14 w-full shrink-0 items-center gap-3 border-b px-4 has-[[data-page-bar-joined]]:border-b-transparent md:px-6">
        {isSmallScreen ? <OpenSidebar className="size-9 shrink-0" /> : null}
        <div ref={setSlot} className="flex min-w-0 flex-1 items-center gap-3" />
      </header>
      {/* `relative` anchors the screens that centre their state over the whole area. */}
      <div className="relative flex min-h-0 flex-1 flex-col">{children}</div>
    </PageBarSlotContext.Provider>
  );
}
