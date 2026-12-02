let principal: string | undefined;

/** Records whose session the requests going out right now belong to. */
export const setSessionPrincipal = (userId: string | undefined): void => {
  principal = userId != null ? `user:${userId}` : undefined;
};

/** Who the requests going out right now belong to, so work one account queued is never sent as
 *  another. */
export const getSessionPrincipal = (): string | undefined => principal;
