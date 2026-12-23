import { ArrowLeft } from 'lucide-react';
import { Button, Spinner } from '@librechat/client';
import { Link, NavLink, useLocation, useNavigate, useParams } from 'react-router-dom';
import type { TChatProject } from 'librechat-data-provider';
import OpenSidebar from '~/components/Chat/Menus/OpenSidebar';
import useDrawerViewport from '~/hooks/Nav/useDrawerViewport';
import ProjectSettingsTab from './ProjectSettingsTab';
import { useProjectQuery } from '~/data-provider';
import ProjectFilesTab from './ProjectFilesTab';
import ProjectChatsTab from './ProjectChatsTab';
import { useLocalize } from '~/hooks';
import { cn } from '~/utils';

type ProjectTab = 'chats' | 'files' | 'settings';

function readProjectTab(pathname: string): ProjectTab {
  if (pathname.endsWith('/settings')) {
    return 'settings';
  }
  if (pathname.endsWith('/files')) {
    return 'files';
  }
  return 'chats';
}

function ProjectTabLink({
  to,
  selected,
  children,
}: {
  to: string;
  selected: boolean;
  children: React.ReactNode;
}) {
  return (
    <NavLink
      to={to}
      end
      role="tab"
      aria-selected={selected}
      className={cn(
        '-mb-px flex h-10 items-center gap-1.5 border-b-2 text-sm no-underline transition-colors',
        'focus-visible:ring-text-primary focus-visible:ring-2 focus-visible:outline-hidden focus-visible:ring-inset',
        selected
          ? 'border-text-primary text-text-primary font-semibold'
          : 'text-text-secondary hover:text-text-primary border-transparent',
      )}
    >
      {children}
    </NavLink>
  );
}

function ProjectHeader({ project, tab }: { project: TChatProject; tab: ProjectTab }) {
  const localize = useLocalize();
  const isSmallScreen = useDrawerViewport();
  const base = `/projects/${encodeURIComponent(project._id)}`;

  return (
    <header className="border-border-light bg-presentation flex shrink-0 flex-col border-b ps-3.5 pe-4 pt-4.5 md:pe-7">
      <div className="flex items-start gap-2.5">
        {isSmallScreen ? <OpenSidebar className="size-[26px] shrink-0" /> : null}
        <Link
          to="/projects"
          aria-label={localize('com_ui_project_back_to_all')}
          className="text-text-secondary hover:text-text-primary focus-visible:ring-text-primary flex size-[26px] shrink-0 items-center justify-center focus-visible:ring-2 focus-visible:outline-hidden"
        >
          <ArrowLeft className="size-3.5 rtl:-scale-x-100" aria-hidden="true" />
        </Link>
        <div className="flex min-w-0 flex-col">
          <nav aria-label={localize('com_ui_breadcrumb')} className="flex h-[26px] items-center">
            <ol className="m-0 flex list-none items-center gap-1.5 p-0 text-xs">
              <li>
                <Link
                  to="/projects"
                  className="text-text-secondary hover:text-text-primary no-underline"
                >
                  {localize('com_ui_projects')}
                </Link>
              </li>
              <li aria-hidden="true" className="text-text-tertiary">
                /
              </li>
            </ol>
          </nav>
          <h1 className="mt-1 text-2xl leading-tight font-semibold tracking-tight wrap-anywhere">
            {project.name}
          </h1>
          {project.description ? (
            <p className="text-text-secondary mt-2 text-xs wrap-anywhere">{project.description}</p>
          ) : null}
        </div>
      </div>
      <div
        role="tablist"
        aria-label={localize('com_ui_project_sections')}
        className="mt-4 flex gap-7 ps-9"
      >
        <ProjectTabLink to={base} selected={tab === 'chats'}>
          {localize('com_ui_chats')}
          <span className="text-text-secondary text-3xs font-normal tabular-nums">
            {project.conversationCount}
          </span>
        </ProjectTabLink>
        <ProjectTabLink to={`${base}/files`} selected={tab === 'files'}>
          {localize('com_ui_project_tab_files')}
        </ProjectTabLink>
        <ProjectTabLink to={`${base}/settings`} selected={tab === 'settings'}>
          {localize('com_ui_project_tab_settings')}
        </ProjectTabLink>
      </div>
    </header>
  );
}

export default function ProjectWorkspace() {
  const localize = useLocalize();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const { projectId = '' } = useParams();
  const { data: project, isLoading } = useProjectQuery(projectId);
  const tab = readProjectTab(pathname);

  if (isLoading) {
    return (
      <div className="bg-surface-primary-alt text-text-primary flex h-full items-center justify-center">
        <Spinner />
      </div>
    );
  }

  if (!project) {
    return (
      <div className="bg-surface-primary-alt flex h-full flex-col items-center justify-center gap-3 px-6 text-center">
        <p className="text-text-secondary text-sm">{localize('com_ui_project_not_found')}</p>
        <Button type="button" variant="outline" size="sm" onClick={() => navigate('/projects')}>
          {localize('com_ui_all_projects')}
        </Button>
      </div>
    );
  }

  return (
    <main className="bg-surface-primary-alt text-text-primary flex h-full min-h-0 min-w-0 flex-col">
      <ProjectHeader project={project} tab={tab} />
      <div role="tabpanel" className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        {tab === 'settings' ? <ProjectSettingsTab key={project._id} project={project} /> : null}
        {tab === 'files' ? <ProjectFilesTab key={project._id} project={project} /> : null}
        {tab === 'chats' ? <ProjectChatsTab key={project._id} project={project} /> : null}
      </div>
    </main>
  );
}
