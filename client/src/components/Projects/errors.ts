type ProjectRequestError = { response?: { status?: number; data?: { code?: string } } };

/** The project endpoints answer a 409 with `project_name_taken` or, for a stale version, `conflict`. */
export const readProjectConflictCode = (error: unknown): string | undefined => {
  const { response } = (error ?? {}) as ProjectRequestError;
  return response?.status === 409 ? response.data?.code : undefined;
};

/** The file endpoints name what went wrong in a stable `code`; a missing entry answers 404. */
export const readProjectFilesErrorCode = (error: unknown): string | undefined => {
  const { response } = (error ?? {}) as ProjectRequestError;
  if (response?.status === 404) {
    return 'not_found';
  }
  return response?.data?.code;
};
