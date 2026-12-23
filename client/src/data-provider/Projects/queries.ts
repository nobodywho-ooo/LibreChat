import { useContext } from 'react';
import { dataService, QueryKeys } from 'librechat-data-provider';
import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import type {
  ProjectAuditLogResponse,
  ProjectListParams,
  ProjectListResponse,
  TChatProject,
  TChatProjectMemberCandidate,
  TFolderSizes,
  TWorkspaceListing,
} from 'librechat-data-provider';
import type {
  UseInfiniteQueryOptions,
  QueryObserverResult,
  UseQueryOptions,
} from '@tanstack/react-query';

import { ProjectNamesContext } from '~/Providers/ProjectNamesContext';

export const useProjectsInfiniteQuery = (
  params: ProjectListParams = {},
  config?: UseInfiniteQueryOptions<ProjectListResponse, unknown>,
) => {
  const { limit } = params;

  return useInfiniteQuery<ProjectListResponse>({
    queryKey: [QueryKeys.projects, { limit }],
    queryFn: ({ pageParam }) => dataService.listProjects({ limit, cursor: pageParam?.toString() }),
    getNextPageParam: (lastPage) => lastPage?.nextCursor ?? undefined,
    keepPreviousData: true,
    staleTime: 5 * 60 * 1000,
    cacheTime: 30 * 60 * 1000,
    ...config,
  });
};

export const useProjectQuery = (
  projectId?: string | null,
  config?: UseQueryOptions<TChatProject>,
): QueryObserverResult<TChatProject, unknown> => {
  return useQuery<TChatProject>(
    [QueryKeys.project, projectId],
    () => dataService.getProjectById(projectId ?? ''),
    {
      enabled: Boolean(projectId),
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
      refetchOnMount: false,
      ...config,
    },
  );
};
/**
 * A project's name for a row that only carries its id. The sidebar already holds the
 * recent projects, so a name found there costs no request; only a project past that
 * list is fetched, once per id. A record written by id (a rename) still wins.
 */
export const useProjectName = (projectId?: string | null): string | undefined => {
  const listed = useContext(ProjectNamesContext);
  const listedName = projectId ? listed?.names.get(projectId) : undefined;
  const { data: project } = useProjectQuery(projectId, {
    enabled: Boolean(projectId) && !listed?.isPending && listedName == null,
  });
  return project?.name ?? listedName;
};
/** One directory of a project's workspace; `path` undefined is the root. */
export const useProjectFilesQuery = (
  projectId?: string | null,
  path?: string,
  config?: UseQueryOptions<TWorkspaceListing>,
): QueryObserverResult<TWorkspaceListing, unknown> => {
  return useQuery<TWorkspaceListing>(
    [QueryKeys.projectFiles, projectId, path ?? ''],
    () => dataService.listProjectFiles(projectId ?? '', path),
    {
      enabled: Boolean(projectId),
      keepPreviousData: true,
      ...config,
    },
  );
};

/** Sizes of the folders in one directory, counted separately so the listing stays fast. */
export const useProjectFolderSizesQuery = (
  projectId?: string | null,
  path?: string,
  config?: UseQueryOptions<TFolderSizes>,
): QueryObserverResult<TFolderSizes, unknown> => {
  return useQuery<TFolderSizes>(
    [QueryKeys.projectFiles, projectId, path ?? '', 'sizes'],
    () => dataService.measureProjectFolders(projectId ?? '', path),
    {
      enabled: Boolean(projectId),
      ...config,
    },
  );
};

export const useProjectAuditLogInfiniteQuery = (
  projectId?: string | null,
  config?: UseInfiniteQueryOptions<ProjectAuditLogResponse, unknown>,
) => {
  return useInfiniteQuery<ProjectAuditLogResponse>({
    queryKey: [QueryKeys.projectAuditLog, projectId],
    queryFn: ({ pageParam }) =>
      dataService.listProjectAuditLog(projectId ?? '', { cursor: pageParam?.toString() }),
    getNextPageParam: (lastPage) => lastPage?.nextCursor ?? undefined,
    enabled: Boolean(projectId),
    refetchOnWindowFocus: false,
    ...config,
  });
};

export const useProjectMemberCandidatesQuery = (
  projectId: string,
  config?: UseQueryOptions<TChatProjectMemberCandidate[]>,
): QueryObserverResult<TChatProjectMemberCandidate[]> => {
  return useQuery<TChatProjectMemberCandidate[]>(
    [QueryKeys.projectMemberCandidates, projectId],
    () => dataService.listProjectMemberCandidates(projectId),
    {
      enabled: Boolean(projectId),
      retry: 1,
      refetchOnWindowFocus: false,
      ...config,
    },
  );
};
