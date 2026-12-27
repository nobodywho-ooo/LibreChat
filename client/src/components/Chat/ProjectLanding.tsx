import { memo } from 'react';
import { useLocalize } from '~/hooks';

function ProjectLanding({ name }: { name: string }) {
  const localize = useLocalize();
  return (
    <div className="flex w-full flex-col items-center px-4 pb-5">
      <p className="text-text-primary text-center text-2xl font-medium wrap-anywhere">
        {localize('com_ui_project_new_chat_heading', { name })}
      </p>
    </div>
  );
}

export default memo(ProjectLanding);
