import { Plus } from 'lucide-react';
import { Button } from '@librechat/client';
import OpenSidebar from '~/components/Chat/Menus/OpenSidebar';
import useDrawerViewport from '~/hooks/Nav/useDrawerViewport';
import { useLocalize } from '~/hooks';

type ProjectsNavBarProps = {
  onCreate: () => void;
};

export default function ProjectsNavBar({ onCreate }: ProjectsNavBarProps) {
  const localize = useLocalize();
  const isSmallScreen = useDrawerViewport();
  return (
    <header className="border-border-light bg-surface-primary-alt sticky top-0 z-10 border-b">
      <div className="flex min-h-14 w-full flex-wrap items-center gap-3 px-4 py-2.5 md:flex-nowrap md:px-6">
        {isSmallScreen ? <OpenSidebar className="size-9 shrink-0" /> : null}
        <h1 className="sr-only">{localize('com_ui_projects')}</h1>
        <div className="ms-auto flex shrink-0 items-center gap-2">
          <Button
            type="button"
            variant="default"
            size="sm"
            shape="round"
            onClick={onCreate}
            className="shrink-0"
          >
            <Plus className="size-4" aria-hidden="true" />
            {localize('com_ui_new_project')}
          </Button>
        </div>
      </div>
    </header>
  );
}
