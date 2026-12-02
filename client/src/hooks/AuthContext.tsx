import { useMemo, useState, useEffect, useContext, useCallback, createContext } from 'react';
import { getDefaultStore } from 'jotai';
import { useNavigate } from 'react-router-dom';
import { useQueryClient } from '@tanstack/react-query';
import { useRecoilState, useSetRecoilState } from 'recoil';
import {
  QueryKeys,
  SystemRoles,
  dataService,
  isSystemRoleName,
  buildLoginRedirectUrl,
} from 'librechat-data-provider';
import type * as t from 'librechat-data-provider';
import type { ReactNode } from 'react';
import type { TAuthConfig, TAuthContext } from '~/common';
import {
  clearTTSCache,
  setTTSCacheOwner,
  getPostLoginRedirect,
  clearPostLoginRedirect,
  clearComposerDraftStorage,
  clearRetainedFileDeletions,
  openFileDeletionRetention,
} from '~/utils';
import {
  useGetRole,
  useGetUserQuery,
  endPullRequestSession,
  clearTitleGenerationState,
  setPullRequestSessionOwner,
  useLogoutUserMutation,
} from '~/data-provider';
import { resetChatFilterSessionAtom } from '~/components/Conversations/chatFilters';
import { resetFacetsAtom } from '~/components/Conversations/facets';
import { setSessionPrincipal } from '~/utils/session';
import store from '~/store';

const AuthContext = (import.meta.hot?.data?.__AuthContext ??
  createContext<TAuthContext | undefined>(undefined)) as React.Context<TAuthContext | undefined>;
if (import.meta.hot) {
  import.meta.hot.data.__AuthContext = AuthContext;
}

const LOGIN_ROUTE_RE = /(?:^|\/)login(?:\/|$)/;

/** Client state that belongs to the session that is ending, so the next account never sees it. */
const endSessionClientState = (): void => {
  getDefaultStore().set(resetChatFilterSessionAtom);
  getDefaultStore().set(resetFacetsAtom);
  clearRetainedFileDeletions();
  clearComposerDraftStorage();
  endPullRequestSession();
  clearTitleGenerationState();
  void clearTTSCache();
};

const AuthContextProvider = ({
  authConfig,
  children,
}: {
  authConfig?: TAuthConfig;
  children: ReactNode;
}) => {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [user, setUser] = useRecoilState(store.user);
  const [error, setError] = useState<string | undefined>(undefined);
  const [isAuthenticated, setIsAuthenticated] = useState<boolean>(false);
  const [isAuthReady, setIsAuthReady] = useState<boolean>(authConfig?.test === true);
  const setQueriesEnabled = useSetRecoilState<boolean>(store.queriesEnabled);

  const userRoleName = user?.role ?? '';
  const isCustomRole = isAuthenticated && !!user?.role && !isSystemRoleName(user.role);

  const { data: userRole = null } = useGetRole(SystemRoles.USER, {
    enabled: !!(isAuthenticated && (user?.role ?? '')),
  });
  const { data: adminRole = null } = useGetRole(SystemRoles.ADMIN, {
    enabled: !!(isAuthenticated && user?.role === SystemRoles.ADMIN),
  });
  const { data: customRole = null } = useGetRole(isCustomRole ? userRoleName : '_', {
    enabled: isCustomRole,
  });

  const userQuery = useGetUserQuery({ enabled: authConfig?.test !== true });
  const { mutate: logoutMutate } = useLogoutUserMutation();

  const startSession = useCallback(
    (sessionUser: t.TUser) => {
      setSessionPrincipal(sessionUser.id);
      setUser(sessionUser);
      setError(undefined);
      setIsAuthenticated(true);
      setIsAuthReady(true);
      setQueriesEnabled(true);
      setTTSCacheOwner(sessionUser.id);
      setPullRequestSessionOwner(sessionUser.id);
      openFileDeletionRetention();
    },
    [setUser, setQueriesEnabled],
  );

  const endSession = useCallback(() => {
    endSessionClientState();
    setSessionPrincipal(undefined);
    setUser(undefined);
    setIsAuthenticated(false);
    setIsAuthReady(true);
  }, [setUser]);

  useEffect(() => {
    if (userQuery.data) {
      startSession(userQuery.data);
      return;
    }
    if (!userQuery.isError) {
      return;
    }
    endSession();
    const onLoginRoute = LOGIN_ROUTE_RE.test(window.location.pathname);
    if (authConfig?.optional !== true && authConfig?.test !== true && !onLoginRoute) {
      navigate(buildLoginRedirectUrl(), { replace: true });
    }
  }, [userQuery.data, userQuery.isError, authConfig, startSession, endSession, navigate]);

  const completeLogin = useCallback(async () => {
    const sessionUser = await queryClient.fetchQuery([QueryKeys.user], () => dataService.getUser());
    startSession(sessionUser);
    const redirect = getPostLoginRedirect(new URLSearchParams(window.location.search));
    navigate(redirect ?? '/c/new', { replace: true });
  }, [queryClient, startSession, navigate]);

  const logout = useCallback(
    (redirect?: string) => {
      clearPostLoginRedirect();
      logoutMutate(undefined, {
        onSettled: () => {
          endSession();
          navigate(redirect ?? '/login', { replace: true });
        },
      });
    },
    [logoutMutate, endSession, navigate],
  );

  const value = useMemo<TAuthContext>(
    () => ({
      user,
      error,
      setError,
      completeLogin,
      logout,
      roles: {
        [SystemRoles.USER]: userRole,
        [SystemRoles.ADMIN]: adminRole,
        ...(isCustomRole && customRole ? { [userRoleName]: customRole } : {}),
      },
      isAuthenticated,
      isAuthReady,
    }),
    [
      user,
      error,
      completeLogin,
      logout,
      userRole,
      adminRole,
      isCustomRole,
      customRole,
      userRoleName,
      isAuthenticated,
      isAuthReady,
    ],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
};

const useAuthContext = () => {
  const context = useContext(AuthContext);

  if (context === undefined) {
    throw new Error('useAuthContext should be used inside AuthProvider');
  }

  return context;
};

export { AuthContextProvider, useAuthContext, AuthContext };
