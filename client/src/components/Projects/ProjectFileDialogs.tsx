import { useId, useState } from 'react';
import {
  Button,
  Input,
  Label,
  Spinner,
  OGDialog,
  OGDialogClose,
  OGDialogTitle,
  OGDialogHeader,
  OGDialogContent,
} from '@librechat/client';
import type { TWorkspaceEntry } from 'librechat-data-provider';
import { useLocalize } from '~/hooks';

type PathDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  label: string;
  help?: string;
  initialValue: string;
  submitLabel: string;
  isSubmitting: boolean;
  error: string | null;
  onSubmit: (value: string) => void;
};

/** One text field that names a path: a new folder's name, or where an entry moves. */
export function ProjectFilePathDialog({
  open,
  onOpenChange,
  title,
  label,
  help,
  initialValue,
  submitLabel,
  isSubmitting,
  error,
  onSubmit,
}: PathDialogProps) {
  const localize = useLocalize();
  const inputId = useId();
  const helpId = `${inputId}-help`;
  const errorId = `${inputId}-error`;
  const [value, setValue] = useState(initialValue);
  const trimmed = value.trim();

  return (
    <OGDialog open={open} onOpenChange={onOpenChange}>
      <OGDialogContent className="w-11/12 max-w-md" showCloseButton={false}>
        <OGDialogHeader>
          <OGDialogTitle>{title}</OGDialogTitle>
        </OGDialogHeader>
        <form
          className="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (trimmed && !isSubmitting) {
              onSubmit(trimmed);
            }
          }}
        >
          <Label htmlFor={inputId} className="text-sm">
            {label}
          </Label>
          <Input
            id={inputId}
            value={value}
            autoComplete="off"
            spellCheck={false}
            aria-invalid={error ? true : undefined}
            aria-describedby={
              [help ? helpId : null, error ? errorId : null].filter(Boolean).join(' ') || undefined
            }
            onChange={(event) => setValue(event.target.value)}
          />
          {help ? (
            <p id={helpId} className="text-text-secondary text-xs">
              {help}
            </p>
          ) : null}
          {error ? (
            <p id={errorId} role="alert" className="text-text-destructive text-xs">
              {error}
            </p>
          ) : null}
          <div className="flex justify-end gap-4 pt-4">
            <OGDialogClose asChild>
              <Button type="button" variant="outline">
                {localize('com_ui_cancel')}
              </Button>
            </OGDialogClose>
            <Button type="submit" variant="submit" disabled={!trimmed || isSubmitting}>
              {isSubmitting ? <Spinner className="size-4" /> : submitLabel}
            </Button>
          </div>
        </form>
      </OGDialogContent>
    </OGDialog>
  );
}

type DeleteDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  entry: TWorkspaceEntry;
  isDeleting: boolean;
  error: string | null;
  onConfirm: () => void;
};

export function ProjectFileDeleteDialog({
  open,
  onOpenChange,
  entry,
  isDeleting,
  error,
  onConfirm,
}: DeleteDialogProps) {
  const localize = useLocalize();

  return (
    <OGDialog open={open} onOpenChange={onOpenChange}>
      <OGDialogContent className="w-11/12 max-w-md" showCloseButton={false}>
        <OGDialogHeader>
          <OGDialogTitle>
            {localize('com_ui_project_files_delete_title', { name: entry.name })}
          </OGDialogTitle>
        </OGDialogHeader>
        <p className="text-text-secondary text-sm wrap-anywhere">
          {localize(
            entry.kind === 'directory'
              ? 'com_ui_project_files_delete_folder_confirm'
              : 'com_ui_project_files_delete_file_confirm',
            { name: entry.path },
          )}
        </p>
        {error ? (
          <p role="alert" className="text-text-destructive text-xs">
            {error}
          </p>
        ) : null}
        <div className="flex justify-end gap-4 pt-4">
          <OGDialogClose asChild>
            <Button type="button" variant="outline">
              {localize('com_ui_cancel')}
            </Button>
          </OGDialogClose>
          <Button type="button" variant="destructive" onClick={onConfirm} disabled={isDeleting}>
            {isDeleting ? <Spinner className="size-4" /> : localize('com_ui_delete')}
          </Button>
        </div>
      </OGDialogContent>
    </OGDialog>
  );
}
