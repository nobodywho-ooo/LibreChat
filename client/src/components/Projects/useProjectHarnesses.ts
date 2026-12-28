import { useQuery } from '@tanstack/react-query';
import { request } from 'librechat-data-provider';

export interface ProjectHarness {
  name: string;
  description: string;
  tools: string[];
  lastRun: {
    state: 'running' | 'waiting_for_answer' | 'done' | 'failed' | 'cancelled';
    at: string;
  } | null;
}

export function useProjectHarnesses(projectId: string) {
  return useQuery(['projectHarnesses', projectId], () =>
    request
      .get<{ harnesses: ProjectHarness[] }>(`/api/projects/${projectId}/harnesses`)
      .then((body) => body.harnesses),
  );
}
