import { ThemeSelector } from '@librechat/client';
import type { TranslationKeys } from '~/hooks';
import { ErrorMessage } from '~/components/Auth/ErrorMessage';
import { DEFAULT_APP_TITLE } from '~/utils';
import { useLocalize } from '~/hooks';

function AuthLayout({
  children,
  header,
  error,
}: {
  children: React.ReactNode;
  header: React.ReactNode;
  error: TranslationKeys | null;
}) {
  const localize = useLocalize();

  return (
    <div className="bg-surface-primary relative flex min-h-screen flex-col">
      <div className="mt-6 h-10 w-full bg-cover">
        <img
          src="assets/logo.svg"
          className="h-full w-full object-contain"
          alt={localize('com_ui_logo', { 0: DEFAULT_APP_TITLE })}
        />
      </div>
      {error != null && (
        <div className="mx-auto sm:max-w-sm">
          <ErrorMessage>{localize(error)}</ErrorMessage>
        </div>
      )}
      <div className="absolute inset-s-0 bottom-0 md:m-4">
        <ThemeSelector />
      </div>
      <main className="flex grow items-center justify-center">
        <div className="bg-surface-primary w-authPageWidth overflow-hidden px-6 py-4 sm:max-w-md sm:rounded-lg">
          <h1 className="text-text-primary mb-4 text-center text-3xl font-semibold select-none">
            {header}
          </h1>
          {children}
        </div>
      </main>
    </div>
  );
}

export default AuthLayout;
