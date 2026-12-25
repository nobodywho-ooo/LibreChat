import type { PageCrumb } from '~/components/PageBar/context';
import { useProjectQuery } from '~/data-provider';
import { useLocalize } from '~/hooks';

export default function useProjectCrumbs(projectId: string | null | undefined): PageCrumb[] {
  const localize = useLocalize();
  const { data: project } = useProjectQuery(projectId);
  if (!projectId) {
    return [];
  }
  return [
    { label: localize('com_ui_projects'), to: '/projects' },
    {
      label: project?.name ?? localize('com_ui_project'),
      to: `/projects/${encodeURIComponent(projectId)}`,
    },
  ];
}
