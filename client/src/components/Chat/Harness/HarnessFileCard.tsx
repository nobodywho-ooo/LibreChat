import { Link } from 'react-router-dom';
import { FileText } from 'lucide-react';
import { projectFileContent, projectFileView } from 'librechat-data-provider';
import { useProjectFilesQuery, useRemoveProjectEntryMutation } from '~/data-provider';
import { buildProjectFileLocation } from '~/components/Projects/fileLocation';
import { formatFileSize } from '~/utils';
import { useLocalize } from '~/hooks';

const LINK_CLASS = 'text-text-primary underline-offset-2 hover:underline';

/** A file a harness saved in the project: where it is, and what the user can do with it. */
export default function HarnessFileCard({
  projectId,
  path,
  harness,
  time,
}: {
  projectId: string;
  path: string;
  harness: string;
  time: string;
}) {
  const localize = useLocalize();
  const slash = path.lastIndexOf('/');
  const folder = slash > 0 ? path.slice(0, slash) : '';
  const name = path.slice(slash + 1);
  const { data: listing, isFetched } = useProjectFilesQuery(projectId, folder);
  const entry = listing?.entries.find((item) => item.path === path || item.name === name);
  const remove = useRemoveProjectEntryMutation();
  const gone = remove.isSuccess || (isFetched && listing != null && !entry);
  const crumbs = [localize('com_ui_project_tab_files'), ...(folder ? folder.split('/') : [])];

  return (
    <div
      aria-label={localize('com_ui_harness_file_saved_by', { name: harness })}
      className="border-border-light bg-presentation border text-sm"
    >
      <div className="flex items-center gap-3 p-3">
        <span className="bg-surface-secondary flex size-10 flex-none items-center justify-center">
          <FileText className="size-4" aria-hidden="true" />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate font-semibold">{name}</span>
          <span className="text-text-secondary mt-0.5 flex flex-wrap items-center gap-1.5 text-xs">
            {crumbs.map((crumb, index) => (
              <span key={`${crumb}-${index}`} className="flex items-center gap-1.5">
                {index > 0 && <span aria-hidden="true">/</span>}
                {crumb}
              </span>
            ))}
            {entry && (
              <>
                <span aria-hidden="true">·</span>
                {formatFileSize(entry.size)}
              </>
            )}
          </span>
        </span>
        <span className="text-text-secondary flex-none text-xs">
          {localize('com_ui_harness_saved_by', { name: harness, time })}
        </span>
      </div>
      <div className="border-border-light flex items-center gap-3.5 border-t px-3 py-2 text-xs">
        {gone ? (
          <span className="text-text-secondary">{localize('com_ui_harness_file_gone')}</span>
        ) : (
          <>
            {entry?.opensInBrowser && (
              <a
                href={projectFileView(projectId, path)}
                target="_blank"
                rel="noopener noreferrer"
                className={LINK_CLASS}
              >
                {localize('com_ui_harness_open')}
              </a>
            )}
            <Link to={buildProjectFileLocation(projectId, path)} className={LINK_CLASS}>
              {localize('com_ui_harness_show_in_files')}
            </Link>
            <a href={projectFileContent(projectId, path)} download={name} className={LINK_CLASS}>
              {localize('com_ui_download')}
            </a>
            <button
              type="button"
              className="text-text-secondary hover:text-text-primary ml-auto underline-offset-2 hover:underline"
              disabled={remove.isLoading}
              onClick={() => remove.mutate({ projectId, path })}
            >
              {localize('com_ui_harness_undo_file')}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
