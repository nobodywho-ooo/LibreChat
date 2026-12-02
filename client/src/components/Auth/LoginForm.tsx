import { useForm } from 'react-hook-form';
import { Button, Input, SecretInput, Spinner, floatingLabel } from '@librechat/client';
import { useLocalize } from '~/hooks';

export type TLoginCredentials = {
  identifier: string;
  password: string;
};

type TLoginFormProps = {
  onSubmit: (credentials: TLoginCredentials) => void;
  isSubmitting: boolean;
};

function LoginForm({ onSubmit, isSubmitting }: TLoginFormProps) {
  const localize = useLocalize();
  const {
    register,
    handleSubmit,
    formState: { errors },
  } = useForm<TLoginCredentials>();

  const renderError = (message?: string) =>
    message ? (
      <span role="alert" className="text-text-destructive mt-1 text-sm">
        {message}
      </span>
    ) : null;

  return (
    <form
      className="mt-6"
      aria-label={localize('com_auth_login_form')}
      method="POST"
      onSubmit={handleSubmit(onSubmit)}
    >
      <div className="mb-4">
        <div className="relative">
          <Input
            colorTransition
            type="text"
            id="identifier"
            autoComplete="email"
            aria-label={localize('com_auth_email')}
            {...register('identifier', { required: localize('com_auth_email_required') })}
            aria-invalid={!!errors.identifier}
            variant="floating"
            placeholder=" "
          />
          <label htmlFor="identifier" className={floatingLabel}>
            {localize('com_auth_email_address')}
          </label>
        </div>
        {renderError(errors.identifier?.message)}
      </div>
      <div className="mb-2">
        <SecretInput
          colorTransition
          id="password"
          autoComplete="current-password"
          aria-label={localize('com_auth_password')}
          {...register('password', { required: localize('com_auth_password_required') })}
          aria-invalid={!!errors.password}
          variant="floating"
          placeholder=" "
          label={localize('com_auth_password')}
        />
        {renderError(errors.password?.message)}
      </div>
      <div className="mt-6">
        <Button
          data-testid="login-button"
          type="submit"
          disabled={isSubmitting}
          variant="submit"
          shape="soft"
          size="auth"
          className="w-full"
        >
          {isSubmitting ? <Spinner /> : localize('com_auth_continue')}
        </Button>
      </div>
    </form>
  );
}

export default LoginForm;
