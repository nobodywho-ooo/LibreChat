import { useEffect, useRef, useState } from 'react';
import { Outlet, useNavigate, useLocation } from 'react-router-dom';
import type { TLoginLayoutContext } from '~/common';
import type { TranslationKeys } from '~/hooks';
import { DEFAULT_APP_TITLE, setDocumentTitle, getPostLoginRedirect } from '~/utils';
import AuthLayout from '~/components/Auth/AuthLayout';
import { useLocalize } from '~/hooks';

export default function StartupLayout({ isAuthenticated }: { isAuthenticated?: boolean }) {
  const [error, setError] = useState<TranslationKeys | null>(null);
  const localize = useLocalize();
  const navigate = useNavigate();
  const location = useLocation();

  const navigateRef = useRef(navigate);
  navigateRef.current = navigate;

  /** Only an already-authenticated arrival is this layout's to redirect; a login that completes
   *  here navigates on its own. */
  useEffect(() => {
    if (!isAuthenticated) {
      return;
    }
    const destination =
      getPostLoginRedirect(new URLSearchParams(window.location.search)) ?? '/c/new';
    navigateRef.current(destination, { replace: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- mount-only by design; see comment above
  }, []);

  useEffect(() => {
    setDocumentTitle(DEFAULT_APP_TITLE, true);
  }, []);

  useEffect(() => {
    setError(null);
  }, [location.pathname]);

  const context: TLoginLayoutContext = { error, setError };

  return (
    <AuthLayout header={localize('com_auth_welcome_back')} error={error}>
      <Outlet context={context} />
    </AuthLayout>
  );
}
