import { Button, Spinner } from '@librechat/client';
import { NavLink, useLocation, useNavigate, useParams } from 'react-router-dom';
import type { TChatProject } from 'librechat-data-provider';
import PageBarContent from '~/components/PageBar/PageBarContent';
import { useProjectHarnesses } from './useProjectHarnesses';
import ProjectHarnessesTab from './ProjectHarnessesTab';
import ProjectSettingsTab from './ProjectSettingsTab';
import { useProjectQuery } from '~/data-provider';
import ProjectFilesTab from './ProjectFilesTab';
import ProjectChatsTab from './ProjectChatsTab';
import { useLocalize } from '~/hooks';
import { cn } from '~/utils';

type ProjectTab = 'chats' | 'files' | 'harnesses' | 'settings';

function readProjectTab(pathname: string): ProjectTab {
  if (pathname.endsWith('/settings')) {
    return 'settings';
  }
  if (pathname.endsWith('/files')) {
    return 'files';
  }
  if (pathname.endsWith('/harnesses')) {
    return 'harnesses';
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
  const base = `/projects/${encodeURIComponent(project._id)}`;
  const { data: harnesses } = useProjectHarnesses(project._id);

  return (
    <header className="border-border-light bg-presentation flex shrink-0 flex-col border-b px-4 md:px-6">
      <h1 className="text-2xl leading-tight font-semibold tracking-tight wrap-anywhere">
        {project.name}
      </h1>
      {project.description ? (
        <p className="text-text-secondary mt-2 text-xs wrap-anywhere">{project.description}</p>
      ) : null}
      <div
        role="tablist"
        aria-label={localize('com_ui_project_sections')}
        className="mt-4 flex gap-7"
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
        <ProjectTabLink to={`${base}/harnesses`} selected={tab === 'harnesses'}>
          {localize('com_ui_project_tab_harnesses')}
          {harnesses ? (
            <span className="text-text-secondary text-3xs font-normal tabular-nums">
              {harnesses.length}
            </span>
          ) : null}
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
  /** The project's name heads the page below, so the bar only leads up to it. */
  const pageBar = (
    <PageBarContent
      crumbs={[{ label: localize('com_ui_projects'), to: '/projects' }]}
      continues
      joined
    />
  );

  if (isLoading) {
    return (
      <div className="bg-surface-primary-alt text-text-primary flex h-full items-center justify-center">
        {pageBar}
        <Spinner />
      </div>
    );
  }

  if (!project) {
    return (
      <div className="bg-surface-primary-alt flex h-full flex-col items-center justify-center gap-3 px-6 text-center">
        {pageBar}
        <p className="text-text-secondary text-sm">{localize('com_ui_project_not_found')}</p>
        <Button type="button" variant="outline" size="sm" onClick={() => navigate('/projects')}>
          {localize('com_ui_all_projects')}
        </Button>
      </div>
    );
  }

  return (
    <main className="bg-surface-primary-alt text-text-primary flex h-full min-h-0 min-w-0 flex-col">
      {pageBar}
      <ProjectHeader project={project} tab={tab} />
      <div role="tabpanel" className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        {tab === 'settings' ? <ProjectSettingsTab key={project._id} project={project} /> : null}
        {tab === 'files' ? <ProjectFilesTab key={project._id} project={project} /> : null}
        {tab === 'harnesses' ? <ProjectHarnessesTab key={project._id} project={project} /> : null}
        {tab === 'chats' ? <ProjectChatsTab key={project._id} project={project} /> : null}
      </div>
    </main>
  );
}
