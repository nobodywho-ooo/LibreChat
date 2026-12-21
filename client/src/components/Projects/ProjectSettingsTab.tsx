import { useId, useRef, useState } from 'react';
import * as Ariakit from '@ariakit/react';
import { useForm } from 'react-hook-form';
import { Check, ChevronDown, Ellipsis, Trash2 } from 'lucide-react';
import {
  Button,
  ControlCombobox,
  DropdownPopup,
  Input,
  Label,
  Spinner,
  Textarea,
  useToastContext,
} from '@librechat/client';
import {
  MAX_CHAT_PROJECT_DESCRIPTION_LENGTH,
  MAX_CHAT_PROJECT_INSTRUCTIONS_LENGTH,
  MAX_CHAT_PROJECT_NAME_LENGTH,
} from 'librechat-data-provider';
import type { TChatProject, TChatProjectMember, TChatProjectRole } from 'librechat-data-provider';
import type { TranslationKeys } from '~/hooks';
import {
  useAddProjectMemberMutation,
  useChangeProjectMemberRoleMutation,
  useGetStartupConfig,
  useProjectMemberCandidatesQuery,
  useRemoveProjectMemberMutation,
  useUpdateProjectMutation,
} from '~/data-provider';
import { PROJECT_ROLE_LABELS, readInitials } from './ProjectActivity';
import ProjectDeleteDialog from './ProjectDeleteDialog';
import { useAuthContext, useLocalize } from '~/hooks';
import { readProjectConflictCode } from './errors';
import { NotificationSeverity } from '~/common';
import { cn } from '~/utils';

const ROLES: TChatProjectRole[] = ['admin', 'member', 'guest'];

const sectionClassName = 'border-border-light bg-presentation border';

const roleButtonClassName =
  'border-border-light text-text-primary hover:bg-surface-hover aria-expanded:bg-surface-hover focus-visible:ring-text-primary text-2xs flex h-7 w-[92px] shrink-0 items-center justify-between border px-2 focus-visible:ring-2 focus-visible:outline-hidden';

const readProjectErrorCode = (error: unknown): string | undefined =>
  (error as { response?: { data?: { code?: string } } } | undefined)?.response?.data?.code;

function useReportProjectSaveError() {
  const localize = useLocalize();
  const { showToast } = useToastContext();
  return (
    error: unknown,
    fallback: 'com_ui_project_rename_error' | 'com_ui_project_instructions_error',
  ) => {
    const conflictMessages = {
      project_name_taken: 'com_ui_project_name_taken',
      conflict: 'com_ui_project_conflict_error',
    } as const;
    const code = readProjectConflictCode(error) as keyof typeof conflictMessages;
    showToast({
      message: localize(conflictMessages[code] ?? fallback),
      severity: NotificationSeverity.ERROR,
      showIcon: true,
    });
  };
}

function ProjectDetailsSection({ project, canEdit }: { project: TChatProject; canEdit: boolean }) {
  const localize = useLocalize();
  const { showToast } = useToastContext();
  const reportError = useReportProjectSaveError();
  const updateProject = useUpdateProjectMutation();
  const { data: startupConfig } = useGetStartupConfig();
  const descriptionLimit =
    startupConfig?.projects?.maxDescriptionLength ?? MAX_CHAT_PROJECT_DESCRIPTION_LENGTH;
  const {
    register,
    handleSubmit,
    reset,
    formState: { errors, isDirty },
  } = useForm({
    values: { name: project.name, description: project.description ?? '' },
    resetOptions: { keepDirtyValues: true },
  });

  const onSubmit = ({ name, description }: { name: string; description: string }) => {
    updateProject.mutate(
      {
        projectId: project._id,
        version: project.version,
        name: name.trim(),
        description: description.trim(),
      },
      {
        onSuccess: (saved) => {
          reset({ name: saved.name, description: saved.description ?? '' });
          showToast({ message: localize('com_ui_project_details_saved'), status: 'success' });
        },
        onError: (error) => reportError(error, 'com_ui_project_rename_error'),
      },
    );
  };

  return (
    <section aria-labelledby="project-settings-details" className={sectionClassName}>
      <form onSubmit={handleSubmit(onSubmit)} className="flex flex-col gap-2.5 p-4">
        <h2 id="project-settings-details" className="m-0 text-sm font-semibold">
          {localize('com_ui_project_details')}
        </h2>
        <Label htmlFor="project-settings-name" variant="secondary">
          {localize('com_ui_project_name')}
        </Label>
        <Input
          id="project-settings-name"
          {...register('name', {
            validate: (value) => value.trim().length > 0 || localize('com_ui_field_required'),
          })}
          maxLength={MAX_CHAT_PROJECT_NAME_LENGTH}
          readOnly={!canEdit || updateProject.isLoading}
          aria-invalid={errors.name ? 'true' : 'false'}
        />
        {errors.name ? (
          <p role="alert" className="text-text-destructive text-xs">
            {errors.name.message}
          </p>
        ) : null}
        <Label htmlFor="project-settings-description" variant="secondary">
          {localize('com_ui_description')}
        </Label>
        <Input
          id="project-settings-description"
          {...register('description')}
          maxLength={descriptionLimit}
          readOnly={!canEdit || updateProject.isLoading}
        />
        {canEdit ? (
          <div className="flex justify-end gap-2 pt-1">
            <Button
              type="button"
              variant="outline"
              size="xs"
              disabled={!isDirty || updateProject.isLoading}
              onClick={() => reset()}
            >
              {localize('com_ui_cancel')}
            </Button>
            <Button
              type="submit"
              variant="submit"
              size="xs"
              disabled={!isDirty || updateProject.isLoading}
            >
              {updateProject.isLoading ? <Spinner className="size-4" /> : localize('com_ui_save')}
            </Button>
          </div>
        ) : null}
      </form>
    </section>
  );
}

function ProjectInstructionsSection({
  project,
  canEdit,
}: {
  project: TChatProject;
  canEdit: boolean;
}) {
  const localize = useLocalize();
  const { showToast } = useToastContext();
  const reportError = useReportProjectSaveError();
  const updateProject = useUpdateProjectMutation();
  const { data: startupConfig } = useGetStartupConfig();
  const instructionsLimit =
    startupConfig?.projects?.maxInstructionsLength ?? MAX_CHAT_PROJECT_INSTRUCTIONS_LENGTH;
  const {
    register,
    handleSubmit,
    reset,
    watch,
    formState: { isDirty },
  } = useForm({
    values: { instructions: project.instructions ?? '' },
    resetOptions: { keepDirtyValues: true },
  });
  const instructions = watch('instructions');

  const onSubmit = ({ instructions: value }: { instructions: string }) => {
    updateProject.mutate(
      { projectId: project._id, version: project.version, instructions: value.trim() },
      {
        onSuccess: (saved) => {
          reset({ instructions: saved.instructions ?? '' });
          showToast({ message: localize('com_ui_project_instructions_saved'), status: 'success' });
        },
        onError: (error) => reportError(error, 'com_ui_project_instructions_error'),
      },
    );
  };

  return (
    <section aria-labelledby="project-settings-instructions" className={sectionClassName}>
      <form onSubmit={handleSubmit(onSubmit)} className="flex flex-col gap-2.5 p-4">
        <h2 id="project-settings-instructions" className="m-0 text-sm font-semibold">
          {localize('com_ui_project_instructions')}
        </h2>
        <p id="project-settings-instructions-help" className="text-text-secondary text-2xs">
          {localize('com_ui_project_instructions_help')}{' '}
          {localize('com_ui_project_instructions_future_turns')}
        </p>
        <Label htmlFor="project-settings-instructions-input" className="sr-only">
          {localize('com_ui_project_instructions_label')}
        </Label>
        <Textarea
          id="project-settings-instructions-input"
          {...register('instructions')}
          rows={8}
          maxLength={instructionsLimit}
          readOnly={!canEdit || updateProject.isLoading}
          aria-describedby="project-settings-instructions-help"
          className="min-h-40 resize-y"
        />
        {canEdit ? (
          <div className="flex items-center justify-end gap-2 pt-1">
            <span className="text-text-secondary text-2xs me-auto tabular-nums">
              {instructions.length}/{instructionsLimit}
            </span>
            <Button
              type="button"
              variant="outline"
              size="xs"
              disabled={!isDirty || updateProject.isLoading}
              onClick={() => reset()}
            >
              {localize('com_ui_cancel')}
            </Button>
            <Button
              type="submit"
              variant="submit"
              size="xs"
              disabled={!isDirty || updateProject.isLoading}
            >
              {updateProject.isLoading ? <Spinner className="size-4" /> : localize('com_ui_save')}
            </Button>
          </div>
        ) : null}
      </form>
    </section>
  );
}

function ProjectMemberRow({
  project,
  member,
  isYou,
  canManage,
}: {
  project: TChatProject;
  member: TChatProjectMember;
  isYou: boolean;
  canManage: boolean;
}) {
  const localize = useLocalize();
  const { showToast } = useToastContext();
  const roleMenuId = useId();
  const moreMenuId = useId();
  const [isRoleMenuOpen, setIsRoleMenuOpen] = useState(false);
  const [isMoreMenuOpen, setIsMoreMenuOpen] = useState(false);
  const changeRole = useChangeProjectMemberRoleMutation();
  const removeMember = useRemoveProjectMemberMutation();
  const displayName = member.name || member.email;
  const roleLabel = localize(PROJECT_ROLE_LABELS[member.role]);
  const isBusy = changeRole.isLoading || removeMember.isLoading;

  const reportError = (error: unknown) => {
    const code = readProjectConflictCode(error);
    showToast({
      message: localize(
        code === 'last_admin' ? 'com_ui_project_last_admin' : 'com_ui_project_member_error',
      ),
      severity: NotificationSeverity.ERROR,
      showIcon: true,
    });
  };

  return (
    <li className="border-border-light flex h-[52px] items-center gap-3 border-t ps-4 pe-2">
      <span
        aria-hidden="true"
        className={cn(
          'text-3xs flex size-7 shrink-0 items-center justify-center font-medium',
          isYou ? 'bg-surface-submit text-text-on-status' : 'bg-surface-tertiary text-text-primary',
        )}
      >
        {readInitials(displayName)}
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-xs">
          {displayName}{' '}
          {isYou ? (
            <span className="text-text-secondary text-3xs">
              {localize('com_ui_project_member_you')}
            </span>
          ) : null}
        </span>
        {member.name ? (
          <span className="text-text-secondary text-2xs block truncate">{member.email}</span>
        ) : null}
      </span>
      {canManage ? (
        <>
          <DropdownPopup
            portal={true}
            focusLoop={true}
            unmountOnHide={true}
            menuId={roleMenuId}
            isOpen={isRoleMenuOpen}
            setIsOpen={setIsRoleMenuOpen}
            trigger={
              <Ariakit.MenuButton
                aria-label={localize('com_ui_project_role_for', {
                  name: displayName,
                  role: roleLabel,
                })}
                disabled={isBusy}
                className={roleButtonClassName}
              >
                {changeRole.isLoading ? <Spinner className="size-3" /> : roleLabel}
                <ChevronDown className="size-2.5" aria-hidden="true" />
              </Ariakit.MenuButton>
            }
            items={ROLES.map((role) => ({
              label: localize(PROJECT_ROLE_LABELS[role]),
              ariaChecked: member.role === role,
              icon:
                member.role === role ? (
                  <Check className="text-text-secondary size-4" aria-hidden="true" />
                ) : (
                  <span className="size-4" aria-hidden="true" />
                ),
              onClick: () => {
                if (role !== member.role) {
                  changeRole.mutate(
                    { projectId: project._id, userId: member.userId, role },
                    { onError: reportError },
                  );
                }
              },
            }))}
          />
          <DropdownPopup
            portal={true}
            focusLoop={true}
            unmountOnHide={true}
            menuId={moreMenuId}
            isOpen={isMoreMenuOpen}
            setIsOpen={setIsMoreMenuOpen}
            trigger={
              <Ariakit.MenuButton
                aria-label={localize('com_ui_project_member_more', { name: displayName })}
                disabled={isBusy}
                className="text-text-secondary hover:bg-surface-hover hover:text-text-primary aria-expanded:bg-surface-hover focus-visible:ring-text-primary flex size-7 shrink-0 items-center justify-center focus-visible:ring-2 focus-visible:outline-hidden"
              >
                <Ellipsis className="size-3.5" aria-hidden="true" />
              </Ariakit.MenuButton>
            }
            items={[
              {
                label: localize('com_ui_project_member_remove'),
                icon: <Trash2 className="text-text-secondary size-4" aria-hidden="true" />,
                onClick: () =>
                  removeMember.mutate(
                    { projectId: project._id, userId: member.userId },
                    { onError: reportError },
                  ),
              },
            ]}
          />
        </>
      ) : (
        <span className="text-text-secondary text-2xs w-[92px] shrink-0 pe-2 text-end">
          {roleLabel}
        </span>
      )}
    </li>
  );
}

function ProjectAddMemberForm({ project }: { project: TChatProject }) {
  const localize = useLocalize();
  const { showToast } = useToastContext();
  const roleMenuId = useId();
  const [userId, setUserId] = useState('');
  const [role, setRole] = useState<TChatProjectRole>('member');
  const [isRoleMenuOpen, setIsRoleMenuOpen] = useState(false);
  const candidates = useProjectMemberCandidatesQuery(project._id);
  const addMember = useAddProjectMemberMutation();
  const roleLabel = localize(PROJECT_ROLE_LABELS[role]);
  const people = candidates.data ?? [];
  const selected = people.find((person) => person.userId === userId);
  const items = people.map((person) => ({
    value: person.userId,
    label: person.name ? `${person.name} · ${person.email}` : person.email,
  }));
  const isEmpty = candidates.isSuccess && people.length === 0;
  let placeholder: TranslationKeys = 'com_ui_project_add_placeholder';
  if (candidates.isError) {
    placeholder = 'com_ui_project_add_load_error';
  } else if (isEmpty) {
    placeholder = 'com_ui_project_add_nobody_left';
  }

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (selected == null || addMember.isLoading) {
      return;
    }
    const displayName = selected.name || selected.email;
    addMember.mutate(
      { projectId: project._id, userId: selected.userId, role },
      {
        onSuccess: () => {
          setUserId('');
          showToast({
            message: localize('com_ui_project_member_added', { name: displayName }),
            severity: NotificationSeverity.SUCCESS,
            showIcon: true,
          });
        },
        onError: (error) => {
          const code = readProjectErrorCode(error);
          showToast({
            message: localize(
              code === 'already_member'
                ? 'com_ui_project_already_member'
                : 'com_ui_project_member_error',
            ),
            severity: NotificationSeverity.ERROR,
            showIcon: true,
          });
        },
      },
    );
  };

  return (
    <form onSubmit={submit} className="flex items-center gap-2 px-4 pb-4">
      <div className="min-w-0 flex-1">
        <ControlCombobox
          selectedValue={userId}
          displayValue={selected ? selected.name || selected.email : undefined}
          selectPlaceholder={localize(placeholder)}
          items={items}
          setValue={setUserId}
          ariaLabel={localize('com_ui_project_add_person')}
          searchPlaceholder={localize('com_ui_project_add_search')}
          isCollapsed={false}
          showCarat={true}
          variant="field"
          matchTriggerWidth={true}
          disabled={addMember.isLoading || !candidates.isSuccess || isEmpty}
        />
      </div>
      <DropdownPopup
        portal={true}
        focusLoop={true}
        unmountOnHide={true}
        menuId={roleMenuId}
        isOpen={isRoleMenuOpen}
        setIsOpen={setIsRoleMenuOpen}
        trigger={
          <Ariakit.MenuButton
            aria-label={localize('com_ui_project_add_role', { role: roleLabel })}
            disabled={addMember.isLoading}
            className={roleButtonClassName}
          >
            {roleLabel}
            <ChevronDown className="size-2.5" aria-hidden="true" />
          </Ariakit.MenuButton>
        }
        items={ROLES.map((option) => ({
          label: localize(PROJECT_ROLE_LABELS[option]),
          ariaChecked: role === option,
          icon:
            role === option ? (
              <Check className="text-text-secondary size-4" aria-hidden="true" />
            ) : (
              <span className="size-4" aria-hidden="true" />
            ),
          onClick: () => setRole(option),
        }))}
      />
      <Button
        type="submit"
        variant="submit"
        size="xs"
        disabled={selected == null || addMember.isLoading}
      >
        {addMember.isLoading ? <Spinner className="size-3" /> : localize('com_ui_project_add')}
      </Button>
    </form>
  );
}

function ProjectPeopleSection({ project }: { project: TChatProject }) {
  const localize = useLocalize();
  const { user } = useAuthContext();
  const members = project.members ?? [];
  const canManage = project.role === 'admin';

  return (
    <section aria-labelledby="project-settings-people" className={sectionClassName}>
      <div className="p-4">
        <h2 id="project-settings-people" className="m-0 text-sm font-semibold">
          {localize('com_ui_project_people')}{' '}
          <span className="text-text-secondary font-normal tabular-nums">{members.length}</span>
        </h2>
      </div>
      {canManage ? <ProjectAddMemberForm project={project} /> : null}
      <ul className="m-0 list-none p-0">
        {members.map((member) => (
          <ProjectMemberRow
            key={member.userId}
            project={project}
            member={member}
            isYou={member.userId === user?.id}
            canManage={canManage}
          />
        ))}
      </ul>
    </section>
  );
}

function ProjectDangerSection({ project }: { project: TChatProject }) {
  const localize = useLocalize();
  const [isDeleteOpen, setIsDeleteOpen] = useState(false);
  const deleteButtonRef = useRef<HTMLButtonElement>(null);

  return (
    <section
      aria-labelledby="project-settings-delete"
      className={cn(sectionClassName, 'flex items-center gap-4 p-4')}
    >
      <div className="min-w-0 flex-1">
        <h2 id="project-settings-delete" className="m-0 text-sm font-semibold">
          {localize('com_ui_delete_project_action')}
        </h2>
        <p className="text-text-secondary text-2xs mt-1">
          {localize('com_ui_project_delete_hint')}
        </p>
      </div>
      <Button
        ref={deleteButtonRef}
        type="button"
        variant="destructive"
        size="xs"
        onClick={() => setIsDeleteOpen(true)}
      >
        {localize('com_ui_delete')}
      </Button>
      <ProjectDeleteDialog
        open={isDeleteOpen}
        onOpenChange={setIsDeleteOpen}
        project={project}
        triggerRef={deleteButtonRef}
      />
    </section>
  );
}

export default function ProjectSettingsTab({ project }: { project: TChatProject }) {
  const canEdit = project.role === 'admin' || project.role === 'member';

  return (
    <div className="flex flex-col gap-5 px-4 pt-5 pb-8 md:px-7">
      <ProjectDetailsSection project={project} canEdit={canEdit} />
      <ProjectInstructionsSection project={project} canEdit={canEdit} />
      <ProjectPeopleSection project={project} />
      {project.role === 'admin' ? <ProjectDangerSection project={project} /> : null}
    </div>
  );
}
