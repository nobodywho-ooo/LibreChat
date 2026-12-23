export const HIGHLIGHT_PARAM = 'file';

/** The Files tab showing the folder that holds `path`, with that file or folder highlighted. */
export function buildProjectFileLocation(projectId: string, path: string): string {
  const slash = path.lastIndexOf('/');
  const params = new URLSearchParams();
  if (slash > 0) {
    params.set('path', path.slice(0, slash));
  }
  params.set(HIGHLIGHT_PARAM, path);
  return `/projects/${projectId}/files?${params.toString()}`;
}
