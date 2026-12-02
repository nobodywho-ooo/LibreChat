import { useEffect, useMemo, useState } from 'react';
import { Button, Spinner } from '@librechat/client';
import { useLocation, useSearchParams } from 'react-router-dom';
import type { IdentityFlow, IdentityLoginRequest, IdentityText } from 'librechat-data-provider';
import type { AxiosError } from 'axios';
import type { TLoginCredentials } from './LoginForm';
import type { TranslationKeys } from '~/hooks';
import { useLoginFlowQuery, useSubmitLoginFlowMutation } from '~/data-provider';
import { ErrorMessage } from '~/components/Auth/ErrorMessage';
import { useAuthContext } from '~/hooks/AuthContext';
import { persistRedirectToSession } from '~/utils';
import { useLocalize } from '~/hooks';
import LoginForm from './LoginForm';

const INVALID_CREDENTIALS = 4000006;

type LoginFailure = Partial<IdentityFlow> & {
  error?: { id?: string };
  redirect_browser_to?: string;
};

type SsoProvider = { id: string; label: string };

const isSessionAvailable = (error: unknown) =>
  (error as AxiosError<LoginFailure>)?.response?.data?.error?.id === 'session_already_available';

const flowErrorKey = (flow: IdentityFlow | undefined): TranslationKeys | null => {
  if (!flow) {
    return null;
  }
  const texts: IdentityText[] = [
    ...(flow.ui.messages ?? []),
    ...flow.ui.nodes.flatMap((node) => node.messages),
  ];
  const errors = texts.filter((text) => text.type === 'error');
  if (errors.length === 0) {
    return null;
  }
  return errors.some((text) => text.id === INVALID_CREDENTIALS)
    ? 'com_auth_error_login'
    : 'com_auth_error_login_server';
};

const csrfToken = (flow: IdentityFlow) => {
  const value = flow.ui.nodes.find((node) => node.attributes.name === 'csrf_token')?.attributes
    .value;
  return typeof value === 'string' ? value : '';
};

const ssoProviders = (flow: IdentityFlow): SsoProvider[] =>
  flow.ui.nodes
    .filter((node) => node.group === 'oidc' && node.attributes.name === 'provider')
    .map((node) => {
      const id = String(node.attributes.value);
      const label = node.meta.label?.context?.provider;
      return { id, label: typeof label === 'string' ? label : id };
    });

function Login() {
  const localize = useLocalize();
  const location = useLocation();
  const [searchParams] = useSearchParams();
  const { completeLogin } = useAuthContext();
  const [failure, setFailure] = useState<TranslationKeys | null>(null);
  const [answeredFlow, setAnsweredFlow] = useState<IdentityFlow | null>(null);

  const flowQuery = useLoginFlowQuery(searchParams.get('flow'));
  const submit = useSubmitLoginFlowMutation();
  const flow = answeredFlow ?? flowQuery.data;

  useEffect(() => {
    const redirectTo =
      searchParams.get('redirect_to') ??
      (location.state as { redirect_to?: string } | null)?.redirect_to;
    if (redirectTo) {
      persistRedirectToSession(redirectTo);
    }
  }, [searchParams, location.state]);

  useEffect(() => {
    if (isSessionAvailable(flowQuery.error)) {
      void completeLogin();
    }
  }, [flowQuery.error, completeLogin]);

  const providers = useMemo(() => (flow ? ssoProviders(flow) : []), [flow]);
  const hasPassword = flow?.ui.nodes.some((node) => node.group === 'password') === true;

  const send = (payload: IdentityLoginRequest) => {
    if (!flow) {
      return;
    }
    setFailure(null);
    setAnsweredFlow(null);
    submit.mutate(
      { flowId: flow.id, payload },
      {
        onSuccess: () => void completeLogin(),
        onError: (error) => {
          const response = (error as AxiosError<LoginFailure>).response;
          if (response?.data?.redirect_browser_to) {
            window.location.href = response.data.redirect_browser_to;
            return;
          }
          if (isSessionAvailable(error)) {
            void completeLogin();
            return;
          }
          if (response?.status === 400 && response.data?.ui) {
            setAnsweredFlow(response.data as IdentityFlow);
            return;
          }
          setAnsweredFlow(null);
          setFailure(
            response?.status === 410
              ? 'com_auth_error_login_expired'
              : 'com_auth_error_login_server',
          );
          void flowQuery.refetch();
        },
      },
    );
  };

  const submitPassword = ({ identifier, password }: TLoginCredentials) =>
    flow && send({ method: 'password', identifier, password, csrf_token: csrfToken(flow) });

  const submitProvider = (provider: string) =>
    flow && send({ method: 'oidc', provider, csrf_token: csrfToken(flow) });

  if (flowQuery.isLoading || isSessionAvailable(flowQuery.error)) {
    return (
      <div className="flex justify-center py-6">
        <Spinner />
      </div>
    );
  }

  const errorKey =
    failure ?? flowErrorKey(flow) ?? (flowQuery.isError ? 'com_auth_error_login_server' : null);

  return (
    <>
      {errorKey != null && <ErrorMessage>{localize(errorKey)}</ErrorMessage>}
      {hasPassword && <LoginForm onSubmit={submitPassword} isSubmitting={submit.isLoading} />}
      {hasPassword && providers.length > 0 && (
        <div className="text-text-secondary my-4 text-center text-sm">
          {localize('com_auth_or')}
        </div>
      )}
      <div className="flex flex-col gap-2">
        {providers.map((provider) => (
          <Button
            key={provider.id}
            type="button"
            variant="outline"
            size="auth"
            shape="soft"
            className="w-full"
            disabled={submit.isLoading}
            onClick={() => submitProvider(provider.id)}
          >
            {localize('com_auth_continue_with', { 0: provider.label })}
          </Button>
        ))}
      </div>
    </>
  );
}

export default Login;
