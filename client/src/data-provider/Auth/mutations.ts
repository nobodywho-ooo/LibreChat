import { useResetRecoilState, useSetRecoilState } from 'recoil';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { MutationKeys, QueryKeys, dataService } from 'librechat-data-provider';
import type { UseMutationOptions, UseMutationResult } from '@tanstack/react-query';
import type * as t from 'librechat-data-provider';
import useClearStates from '~/hooks/Config/useClearStates';
import { clearAllConversationStorage } from '~/utils';
import store from '~/store';

/* login/logout */
export const useSubmitLoginFlowMutation = (): UseMutationResult<
  unknown,
  unknown,
  { flowId: string; payload: t.IdentityLoginRequest },
  unknown
> =>
  useMutation([MutationKeys.submitLoginFlow], {
    mutationFn: ({ flowId, payload }) => dataService.submitLoginFlow(flowId, payload),
  });

export const useLogoutUserMutation = (
  options?: t.LogoutOptions,
): UseMutationResult<void, unknown, undefined, unknown> => {
  const queryClient = useQueryClient();
  const clearStates = useClearStates();
  const resetDefaultPreset = useResetRecoilState(store.defaultPreset);
  const setQueriesEnabled = useSetRecoilState<boolean>(store.queriesEnabled);

  return useMutation([MutationKeys.logoutUser], {
    mutationFn: () => dataService.logout(),
    ...(options || {}),
    onSettled: (...args) => {
      setQueriesEnabled(false);
      resetDefaultPreset();
      clearStates();
      queryClient.removeQueries();
      options?.onSettled?.(...args);
    },
  });
};

/* User */
export const useDeleteUserMutation = (
  options?: t.MutationOptions<unknown, t.TDeleteUserRequest | undefined>,
): UseMutationResult<unknown, unknown, t.TDeleteUserRequest | undefined, unknown> => {
  const queryClient = useQueryClient();
  const clearStates = useClearStates();
  const resetDefaultPreset = useResetRecoilState(store.defaultPreset);

  return useMutation([MutationKeys.deleteUser], {
    mutationFn: (payload?: t.TDeleteUserRequest) => dataService.deleteUser(payload),
    ...(options || {}),
    onSuccess: (...args) => {
      resetDefaultPreset();
      clearStates();
      clearAllConversationStorage();
      queryClient.removeQueries();
      options?.onSuccess?.(...args);
    },
  });
};

export const useUpdateUserPreferencesMutation = (
  options?: UseMutationOptions<
    t.TUpdateUserPreferencesResponse,
    Error,
    t.TUpdateUserPreferencesRequest
  >,
): UseMutationResult<
  t.TUpdateUserPreferencesResponse,
  Error,
  t.TUpdateUserPreferencesRequest,
  unknown
> => {
  const queryClient = useQueryClient();
  return useMutation<t.TUpdateUserPreferencesResponse, Error, t.TUpdateUserPreferencesRequest>(
    [MutationKeys.updateUserPreferences],
    (preferences: t.TUpdateUserPreferencesRequest) =>
      dataService.updateUserPreferences(preferences),
    {
      ...options,
      onSuccess: (data, ...args) => {
        queryClient.setQueryData<t.TUser>([QueryKeys.user], (user) =>
          user
            ? {
                ...user,
                personalization: {
                  ...user.personalization,
                  ...data.preferences,
                },
              }
            : user,
        );
        options?.onSuccess?.(data, ...args);
      },
    },
  );
};

export const useRequestEmailChangeMutation = (
  options?: t.MutationOptions<t.TEmailChangeResponse, t.TRequestEmailChange>,
): UseMutationResult<t.TEmailChangeResponse, unknown, t.TRequestEmailChange, unknown> => {
  return useMutation({
    mutationFn: (payload: t.TRequestEmailChange) => dataService.requestEmailChange(payload),
    ...(options ?? {}),
  });
};

export const useConfirmEmailChangeMutation = (
  options?: t.MutationOptions<t.TEmailChangeResponse, t.TConfirmEmailChange>,
): UseMutationResult<t.TEmailChangeResponse, unknown, t.TConfirmEmailChange, unknown> => {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (payload: t.TConfirmEmailChange) => dataService.confirmEmailChange(payload),
    ...(options ?? {}),
    onSuccess: (...args) => {
      queryClient.invalidateQueries([QueryKeys.user]);
      options?.onSuccess?.(...args);
    },
  });
};
