import { useContext } from 'react';
import { dataService, QueryKeys } from 'librechat-data-provider';
import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import type {
  ProjectAuditLogResponse,
  ProjectAvailableFilesParams,
  ProjectAvailableFilesResponse,
  ProjectListParams,
  ProjectListResponse,
  TChatProject,
  TChatProjectFile,
  TChatProjectMemberCandidate,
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
export const useProjectFilesQuery = (
  projectId?: string | null,
  config?: UseQueryOptions<TChatProjectFile[]>,
): QueryObserverResult<TChatProjectFile[], unknown> => {
  return useQuery<TChatProjectFile[]>(
    [QueryKeys.projectFiles, projectId],
    () => dataService.getProjectFiles(projectId ?? ''),
    {
      enabled: Boolean(projectId),
      refetchOnWindowFocus: false,
      ...config,
    },
  );
};
export const useProjectAvailableFilesInfiniteQuery = (
  projectId?: string | null,
  params: ProjectAvailableFilesParams = {},
  config?: UseInfiniteQueryOptions<ProjectAvailableFilesResponse, unknown>,
) => {
  const queryParams = { limit: params.limit, search: params.search };

  return useInfiniteQuery<ProjectAvailableFilesResponse>({
    queryKey: [QueryKeys.projectAvailableFiles, projectId, queryParams],
    queryFn: ({ pageParam }) =>
      dataService.getAvailableProjectFiles(projectId ?? '', {
        ...queryParams,
        cursor: pageParam?.toString(),
      }),
    getNextPageParam: (lastPage) => lastPage?.nextCursor ?? undefined,
    enabled: Boolean(projectId),
    refetchOnWindowFocus: false,
    ...config,
  });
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
