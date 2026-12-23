import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import * as Ariakit from '@ariakit/react';
import { useSearchParams } from 'react-router-dom';
import { projectFileContent, projectFileView } from 'librechat-data-provider';
import { Button, DropdownPopup, Input, Skeleton, buttonVariants } from '@librechat/client';
import {
  Download,
  Ellipsis,
  File,
  FileArchive,
  FileAudio,
  FileCode,
  FileImage,
  FileJson,
  FilePen,
  FileSpreadsheet,
  FileText,
  FileVideo,
  Folder,
  FolderPlus,
  Link2,
  Plus,
  Presentation,
  Trash2,
  X,
} from 'lucide-react';
import type { TChatProject, TFolderSize, TWorkspaceEntry } from 'librechat-data-provider';
import type { LucideIcon } from 'lucide-react';
import type { TranslationKeys } from '~/hooks';
import type { MenuItemProps } from '~/common';
import {
  useProjectFilesQuery,
  useProjectFolderSizesQuery,
  useMoveProjectEntryMutation,
  useRemoveProjectEntryMutation,
  useUploadProjectFileMutation,
  useCreateProjectDirectoryMutation,
} from '~/data-provider';
import { ProjectFileDeleteDialog, ProjectFilePathDialog } from './ProjectFileDialogs';
import { readProjectFilesErrorCode } from './errors';
import { HIGHLIGHT_PARAM } from './fileLocation';
import { formatProjectTime } from './time';
import { formatFileSize } from '~/utils';
import { useLocalize } from '~/hooks';
import { cn } from '~/utils';

const ERROR_LABELS: Record<string, TranslationKeys> = {
  file_exists: 'com_ui_project_files_error_exists',
  parent_not_found: 'com_ui_project_files_error_parent',
  invalid_path: 'com_ui_project_files_error_invalid_path',
  file_too_large: 'com_ui_project_files_error_too_large',
  invalid_move: 'com_ui_project_files_error_invalid_move',
  not_a_directory: 'com_ui_project_files_error_not_directory',
  not_found: 'com_ui_project_files_error_not_found',
};

function formatEntrySize(
  entry: TWorkspaceEntry,
  folder: TFolderSize | undefined,
  localize: ReturnType<typeof useLocalize>,
): string | null {
  if (entry.kind === 'file') {
    return formatFileSize(entry.size);
  }
  if (entry.kind !== 'directory' || !folder) {
    return null;
  }
  const size = formatFileSize(folder.size);
  return folder.complete ? size : localize('com_ui_project_files_size_at_least', { size });
}

function describeOwner(
  entry: TWorkspaceEntry,
  localize: ReturnType<typeof useLocalize>,
): string | null {
  if (entry.owner === 'agent') {
    return localize('com_ui_project_files_owner_agent');
  }
  return entry.createdBy;
}

function readEmptyLabel(isError: boolean, isSearching: boolean): TranslationKeys {
  if (isError) {
    return 'com_ui_project_files_load_error';
  }
  return isSearching ? 'com_ui_project_files_no_match' : 'com_ui_project_files_empty';
}

type UploadStatus = 'uploading' | 'failed' | 'exists';

type UploadItem = {
  id: string;
  file: File;
  path: string;
  progress: number;
  status: UploadStatus;
  error?: string;
};

type DialogState =
  | { kind: 'folder' }
  | { kind: 'move'; entry: TWorkspaceEntry }
  | { kind: 'delete'; entry: TWorkspaceEntry }
  | null;

const joinPath = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);

function downloadEntry(projectId: string, entry: TWorkspaceEntry) {
  const link = document.createElement('a');
  link.href = projectFileContent(projectId, entry.path);
  link.download = entry.name;
  link.rel = 'noopener';
  link.click();
}

const FILE_ICONS: [LucideIcon, string][] = [
  [FileText, 'pdf doc docx odt rtf txt md markdown log'],
  [FileSpreadsheet, 'xls xlsx xlsm ods csv tsv'],
  [Presentation, 'ppt pptx odp key'],
  [FileImage, 'png jpg jpeg gif webp svg bmp tif tiff heic avif ico'],
  [FileVideo, 'mp4 mov webm mkv avi m4v'],
  [FileAudio, 'mp3 wav ogg flac m4a aac opus'],
  [FileArchive, 'zip tar gz tgz bz2 xz 7z rar'],
  [FileJson, 'json jsonl yaml yml toml xml'],
  [FileCode, 'py js jsx ts tsx rs go java c h cpp rb php sh sql html css ipynb r'],
];

const ICONS_BY_EXTENSION = new Map(
  FILE_ICONS.flatMap(([icon, extensions]) =>
    extensions.split(' ').map((extension) => [extension, icon] as const),
  ),
);

function findFileIcon(name: string): LucideIcon {
  const dot = name.lastIndexOf('.');
  if (dot <= 0) {
    return File;
  }
  return ICONS_BY_EXTENSION.get(name.slice(dot + 1).toLowerCase()) ?? File;
}

function EntryIcon({ entry }: { entry: TWorkspaceEntry }) {
  const className = 'text-text-secondary size-3.5 shrink-0';
  if (entry.kind === 'directory') {
    return <Folder className={className} aria-hidden="true" />;
  }
  if (entry.kind === 'symlink') {
    return <Link2 className={className} aria-hidden="true" />;
  }
  const Icon = findFileIcon(entry.name);
  return <Icon className={className} aria-hidden="true" />;
}

const ENTRY_LINK_CLASS =
  'focus-visible:ring-text-primary flex min-w-0 items-center gap-2 text-start focus-visible:ring-2 focus-visible:outline-hidden';

function EntryName({
  projectId,
  entry,
  onOpenDir,
}: {
  projectId: string;
  entry: TWorkspaceEntry;
  onOpenDir: (path: string) => void;
}) {
  const localize = useLocalize();
  if (entry.kind === 'directory') {
    return (
      <button
        type="button"
        onClick={() => onOpenDir(entry.path)}
        aria-label={localize('com_ui_project_files_open_folder', { name: entry.name })}
        className={ENTRY_LINK_CLASS}
      >
        <EntryIcon entry={entry} />
        <span className="truncate font-medium">{entry.name}</span>
      </button>
    );
  }
  if (entry.opensInBrowser) {
    return (
      <a
        href={projectFileView(projectId, entry.path)}
        target="_blank"
        rel="noopener noreferrer"
        title={entry.name}
        className={cn(ENTRY_LINK_CLASS, 'hover:underline')}
      >
        <EntryIcon entry={entry} />
        <span className="truncate font-medium">{entry.name}</span>
      </a>
    );
  }
  return (
    <span className="flex min-w-0 items-center gap-2">
      <EntryIcon entry={entry} />
      <span className="truncate font-medium" title={entry.name}>
        {entry.name}
      </span>
    </span>
  );
}

function EntryOptions({
  projectId,
  entry,
  canWrite,
  onMove,
  onDelete,
}: {
  projectId: string;
  entry: TWorkspaceEntry;
  canWrite: boolean;
  onMove: () => void;
  onDelete: () => void;
}) {
  const localize = useLocalize();
  const menuId = useId();
  const [isOpen, setIsOpen] = useState(false);

  const items = useMemo<MenuItemProps[]>(() => {
    const result: MenuItemProps[] = [];
    if (entry.kind === 'file') {
      result.push({
        label: localize('com_ui_download'),
        onClick: () => downloadEntry(projectId, entry),
        icon: <Download className="text-text-secondary size-4" aria-hidden="true" />,
      });
    }
    if (canWrite) {
      result.push(
        {
          label: localize('com_ui_project_files_move'),
          onClick: onMove,
          icon: <FilePen className="text-text-secondary size-4" aria-hidden="true" />,
        },
        {
          label: localize('com_ui_delete'),
          onClick: onDelete,
          icon: <Trash2 className="text-text-secondary size-4" aria-hidden="true" />,
        },
      );
    }
    return result;
  }, [canWrite, entry, localize, onDelete, onMove, projectId]);

  if (items.length === 0) {
    return null;
  }

  return (
    <DropdownPopup
      portal={true}
      focusLoop={true}
      unmountOnHide={true}
      menuId={menuId}
      isOpen={isOpen}
      setIsOpen={setIsOpen}
      className="z-[125]"
      minWidth="11rem"
      iconClassName="me-2"
      trigger={
        <Ariakit.MenuButton
          aria-label={localize('com_ui_project_files_actions', { name: entry.name })}
          className={cn(
            buttonVariants({ variant: 'row-action', size: 'icon-sm' }),
            'text-text-secondary',
            isOpen && 'bg-surface-hover-alt text-text-primary',
          )}
        >
          <Ellipsis className="size-4" aria-hidden="true" />
        </Ariakit.MenuButton>
      }
      items={items}
    />
  );
}

function FolderPath({ dir, onOpen }: { dir: string; onOpen: (dir: string) => void }) {
  const localize = useLocalize();
  const segments = dir ? dir.split('/') : [];
  const crumbs = [
    { label: localize('com_ui_project_files_root'), path: '' },
    ...segments.map((name, index) => ({
      label: name,
      path: segments.slice(0, index + 1).join('/'),
    })),
  ];

  return (
    <nav
      aria-label={localize('com_ui_project_files_path')}
      className="flex min-h-[22px] items-center"
    >
      <ol className="m-0 flex list-none flex-wrap items-center gap-1.5 p-0 text-sm">
        {crumbs.map((crumb, index) => {
          const isLast = index === crumbs.length - 1;
          return (
            <li key={crumb.path} className="flex items-center gap-1.5">
              {isLast ? (
                <span aria-current="page" className="font-semibold wrap-anywhere">
                  {crumb.label}
                </span>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={() => onOpen(crumb.path)}
                    className="text-text-secondary hover:text-text-primary focus-visible:ring-text-primary wrap-anywhere focus-visible:ring-2 focus-visible:outline-hidden"
                  >
                    {crumb.label}
                  </button>
                  <span aria-hidden="true" className="text-text-tertiary">
                    /
                  </span>
                </>
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

function UploadList({
  uploads,
  onReplace,
  onDismiss,
}: {
  uploads: UploadItem[];
  onReplace: (item: UploadItem) => void;
  onDismiss: (id: string) => void;
}) {
  const localize = useLocalize();
  if (uploads.length === 0) {
    return null;
  }

  return (
    <ul
      aria-label={localize('com_ui_project_files_uploads')}
      className="border-border-light bg-presentation m-0 flex list-none flex-col border p-0"
    >
      {uploads.map((item) => (
        <li
          key={item.id}
          className="border-border-light flex min-h-10 items-center gap-3 border-b px-3.5 py-2 text-xs last:border-b-0"
        >
          <File className="text-text-secondary size-3.5 shrink-0" aria-hidden="true" />
          <span className="min-w-0 flex-1 truncate font-medium" title={item.path}>
            {item.path}
          </span>
          {item.status === 'uploading' ? (
            <div className="flex w-40 items-center gap-2">
              <div
                role="progressbar"
                aria-label={item.path}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(item.progress * 100)}
                className="bg-surface-tertiary h-1 flex-1"
              >
                <div
                  className="bg-text-primary h-full"
                  style={{ width: `${Math.round(item.progress * 100)}%` }}
                />
              </div>
              <span className="text-text-secondary w-9 text-end tabular-nums">
                {Math.round(item.progress * 100)}%
              </span>
            </div>
          ) : (
            <>
              <span role="alert" className="text-text-destructive">
                {item.error}
              </span>
              {item.status === 'exists' ? (
                <Button type="button" variant="outline" size="xs" onClick={() => onReplace(item)}>
                  {localize('com_ui_project_files_replace')}
                </Button>
              ) : null}
              <button
                type="button"
                aria-label={localize('com_ui_project_files_dismiss')}
                onClick={() => onDismiss(item.id)}
                className={cn(
                  buttonVariants({ variant: 'row-action', size: 'icon-sm' }),
                  'text-text-secondary',
                )}
              >
                <X className="size-3.5" aria-hidden="true" />
              </button>
            </>
          )}
        </li>
      ))}
    </ul>
  );
}

export default function ProjectFilesTab({ project }: { project: TChatProject }) {
  const localize = useLocalize();
  const searchId = useId();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [searchParams, setSearchParams] = useSearchParams();
  const dir = searchParams.get('path') ?? '';
  const highlighted = searchParams.get(HIGHLIGHT_PARAM);
  const highlightedRow = useRef<HTMLTableRowElement>(null);
  const [search, setSearch] = useState('');
  const [uploads, setUploads] = useState<UploadItem[]>([]);
  const [dialog, setDialog] = useState<DialogState>(null);
  const [dialogError, setDialogError] = useState<string | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const canWrite = project.role !== 'guest';

  const { data, isLoading, isError } = useProjectFilesQuery(project._id, dir || undefined);
  const { data: folderSizes } = useProjectFolderSizesQuery(project._id, dir || undefined);
  const sizeByPath = useMemo(
    () => new Map((folderSizes?.folders ?? []).map((folder) => [folder.path, folder])),
    [folderSizes?.folders],
  );
  const uploadFile = useUploadProjectFileMutation();
  const createDirectory = useCreateProjectDirectoryMutation();
  const moveEntry = useMoveProjectEntryMutation();
  const removeEntry = useRemoveProjectEntryMutation();

  const describeError = useCallback(
    (error: unknown) => {
      const code = readProjectFilesErrorCode(error);
      return localize((code && ERROR_LABELS[code]) || 'com_ui_project_files_error_generic');
    },
    [localize],
  );

  const openDir = useCallback(
    (path: string) => {
      setSearch('');
      setSearchParams(path ? { path } : {});
    },
    [setSearchParams],
  );

  const closeDialog = () => {
    setDialog(null);
    setDialogError(null);
  };

  const updateUpload = (id: string, change: Partial<UploadItem>) =>
    setUploads((items) => items.map((item) => (item.id === id ? { ...item, ...change } : item)));

  const startUpload = useCallback(
    async (item: UploadItem, overwrite = false) => {
      try {
        await uploadFile.mutateAsync({
          projectId: project._id,
          path: item.path,
          file: item.file,
          overwrite,
          onProgress: (progress) => updateUpload(item.id, { progress }),
        });
        setUploads((items) => items.filter((other) => other.id !== item.id));
      } catch (error) {
        const exists = readProjectFilesErrorCode(error) === 'file_exists';
        updateUpload(item.id, {
          status: exists ? 'exists' : 'failed',
          error: describeError(error),
        });
      }
    },
    [describeError, project._id, uploadFile],
  );

  const uploadFiles = useCallback(
    async (files: FileList | File[]) => {
      const items: UploadItem[] = Array.from(files).map((file) => ({
        id: crypto.randomUUID(),
        file,
        path: joinPath(dir, file.name),
        progress: 0,
        status: 'uploading',
      }));
      setUploads((current) => [...current, ...items]);
      for (const item of items) {
        await startUpload(item);
      }
    },
    [dir, startUpload],
  );

  const replaceUpload = (item: UploadItem) => {
    updateUpload(item.id, { status: 'uploading', progress: 0, error: undefined });
    startUpload(item, true);
  };

  const entries = useMemo(() => {
    const all = data?.entries ?? [];
    const needle = search.trim().toLocaleLowerCase();
    return needle ? all.filter((entry) => entry.name.toLocaleLowerCase().includes(needle)) : all;
  }, [data?.entries, search]);

  const isHighlightMissing =
    highlighted != null &&
    data != null &&
    !data.entries.some((entry) => entry.path === highlighted);

  useEffect(() => {
    highlightedRow.current?.scrollIntoView({ block: 'center' });
  }, [highlighted, data?.entries]);

  const timeLabels = {
    today: localize('com_ui_date_today'),
    yesterday: localize('com_ui_date_yesterday'),
  };

  const submitFolder = (name: string) => {
    createDirectory.mutate(
      { projectId: project._id, path: joinPath(dir, name) },
      { onSuccess: closeDialog, onError: (error) => setDialogError(describeError(error)) },
    );
  };

  const submitMove = (entry: TWorkspaceEntry, to: string) => {
    moveEntry.mutate(
      {
        projectId: project._id,
        from: entry.path,
        to: to.replace(/^\/+|\/+$/g, ''),
      },
      { onSuccess: closeDialog, onError: (error) => setDialogError(describeError(error)) },
    );
  };

  const confirmDelete = (entry: TWorkspaceEntry) => {
    removeEntry.mutate(
      { projectId: project._id, path: entry.path },
      { onSuccess: closeDialog, onError: (error) => setDialogError(describeError(error)) },
    );
  };

  const dropProps = canWrite
    ? {
        onDragOver: (event: React.DragEvent) => {
          if (event.dataTransfer.types.includes('Files')) {
            event.preventDefault();
            setIsDragging(true);
          }
        },
        onDragLeave: (event: React.DragEvent) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
            setIsDragging(false);
          }
        },
        onDrop: (event: React.DragEvent) => {
          event.preventDefault();
          setIsDragging(false);
          if (event.dataTransfer.files.length > 0) {
            uploadFiles(event.dataTransfer.files);
          }
        },
      }
    : {};

  return (
    <div className="flex flex-1 flex-col gap-3.5 px-4 py-5 md:px-7">
      <div className="flex flex-wrap items-center gap-2">
        <label htmlFor={searchId} className="sr-only">
          {localize('com_ui_project_files_search')}
        </label>
        <Input
          id={searchId}
          type="search"
          value={search}
          placeholder={localize('com_ui_project_files_search')}
          onChange={(event) => setSearch(event.target.value)}
          className="w-full max-w-sm"
        />
        {canWrite ? (
          <div className="ms-auto flex items-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="xs"
              onClick={() => setDialog({ kind: 'folder' })}
            >
              <FolderPlus className="size-3.5" aria-hidden="true" />
              {localize('com_ui_project_files_new_folder')}
            </Button>
            <Button
              type="button"
              variant="submit"
              size="xs"
              onClick={() => fileInputRef.current?.click()}
            >
              <Plus className="size-3.5" aria-hidden="true" />
              {localize('com_ui_upload')}
            </Button>
            <input
              ref={fileInputRef}
              type="file"
              multiple
              hidden
              onChange={(event) => {
                if (event.target.files?.length) {
                  uploadFiles(event.target.files);
                }
                event.target.value = '';
              }}
            />
          </div>
        ) : null}
      </div>
      <FolderPath dir={dir} onOpen={openDir} />
      {canWrite && data ? (
        <p className="text-text-secondary text-xs">
          {localize(
            data.protectsUploads
              ? 'com_ui_project_files_upload_hint'
              : 'com_ui_project_files_agent_folder_hint',
          )}
        </p>
      ) : null}
      {isHighlightMissing ? (
        <p role="status" className="text-text-secondary text-xs">
          {localize('com_ui_project_files_missing', { name: highlighted })}
        </p>
      ) : null}
      <UploadList
        uploads={uploads}
        onReplace={replaceUpload}
        onDismiss={(id) => setUploads((items) => items.filter((item) => item.id !== id))}
      />
      <div
        {...dropProps}
        className={cn(
          'border-border-light bg-presentation relative border',
          isDragging && 'border-border-heavy',
        )}
      >
        {isDragging ? (
          <div className="bg-surface-primary/90 absolute inset-0 z-10 flex items-center justify-center text-sm font-medium">
            {localize('com_ui_project_files_drop', {
              folder: dir || localize('com_ui_project_files_root'),
            })}
          </div>
        ) : null}
        <table className="w-full border-collapse text-start text-xs">
          <thead>
            <tr className="border-border-light text-text-secondary text-3xs border-b">
              <th scope="col" className="px-3.5 py-2.5 text-start font-medium">
                {localize('com_ui_name')}
              </th>
              <th scope="col" className="w-24 px-3.5 py-2.5 text-end font-medium">
                {localize('com_ui_size')}
              </th>
              <th
                scope="col"
                className="hidden w-32 px-3.5 py-2.5 text-start font-medium md:table-cell"
              >
                {localize('com_ui_project_files_owner')}
              </th>
              <th
                scope="col"
                className="hidden w-48 px-3.5 py-2.5 text-start font-medium sm:table-cell"
              >
                {localize('com_ui_project_files_last_change')}
              </th>
              <th scope="col" className="w-11 px-3.5 py-2.5">
                <span className="sr-only">{localize('com_ui_project_files_actions_column')}</span>
              </th>
            </tr>
          </thead>
          <tbody aria-busy={isLoading}>
            {isLoading
              ? Array.from({ length: 4 }, (_, index) => (
                  <tr key={index} className="border-border-light h-10 border-b last:border-b-0">
                    <td colSpan={5} className="px-3.5">
                      <Skeleton className="h-4 w-1/3 rounded-none" />
                    </td>
                  </tr>
                ))
              : entries.map((entry) => (
                  <tr
                    key={entry.path}
                    ref={entry.path === highlighted ? highlightedRow : undefined}
                    data-highlighted={entry.path === highlighted || undefined}
                    className={cn(
                      'border-border-light hover:bg-surface-hover h-10 border-b last:border-b-0',
                      entry.path === highlighted && 'bg-surface-active hover:bg-surface-active',
                    )}
                  >
                    <td className="max-w-0 px-3.5">
                      <div className="flex items-center gap-2">
                        <EntryName projectId={project._id} entry={entry} onOpenDir={openDir} />
                      </div>
                    </td>
                    <td className="text-text-secondary text-2xs px-3.5 text-end tabular-nums">
                      {formatEntrySize(entry, sizeByPath.get(entry.path), localize)}
                    </td>
                    <td className="text-text-secondary text-2xs hidden px-3.5 md:table-cell">
                      {describeOwner(entry, localize)}
                    </td>
                    <td className="text-text-secondary text-2xs hidden px-3.5 sm:table-cell">
                      {entry.modifiedAt ? (
                        <time dateTime={entry.modifiedAt}>
                          {formatProjectTime(entry.modifiedAt, timeLabels)}
                        </time>
                      ) : null}
                    </td>
                    <td className="px-2">
                      <EntryOptions
                        projectId={project._id}
                        entry={entry}
                        canWrite={canWrite}
                        onMove={() => setDialog({ kind: 'move', entry })}
                        onDelete={() => setDialog({ kind: 'delete', entry })}
                      />
                    </td>
                  </tr>
                ))}
          </tbody>
        </table>
        {!isLoading && (isError || entries.length === 0) ? (
          <p className="text-text-secondary p-4 text-xs">
            {localize(readEmptyLabel(isError, search.trim() !== ''))}
          </p>
        ) : null}
      </div>
      {data?.truncated ? (
        <p className="text-text-secondary text-xs">{localize('com_ui_project_files_truncated')}</p>
      ) : null}
      {dialog?.kind === 'folder' ? (
        <ProjectFilePathDialog
          open={true}
          onOpenChange={(open) => !open && closeDialog()}
          title={localize('com_ui_project_files_new_folder')}
          label={localize('com_ui_project_files_folder_name')}
          initialValue=""
          submitLabel={localize('com_ui_create')}
          isSubmitting={createDirectory.isLoading}
          error={dialogError}
          onSubmit={submitFolder}
        />
      ) : null}
      {dialog?.kind === 'move' ? (
        <ProjectFilePathDialog
          open={true}
          onOpenChange={(open) => !open && closeDialog()}
          title={localize('com_ui_project_files_move')}
          label={localize('com_ui_project_files_new_path')}
          help={localize('com_ui_project_files_new_path_help')}
          initialValue={dialog.entry.path}
          submitLabel={localize('com_ui_save')}
          isSubmitting={moveEntry.isLoading}
          error={dialogError}
          onSubmit={(to) => submitMove(dialog.entry, to)}
        />
      ) : null}
      {dialog?.kind === 'delete' ? (
        <ProjectFileDeleteDialog
          open={true}
          onOpenChange={(open) => !open && closeDialog()}
          entry={dialog.entry}
          isDeleting={removeEntry.isLoading}
          error={dialogError}
          onConfirm={() => confirmDelete(dialog.entry)}
        />
      ) : null}
    </div>
  );
}
