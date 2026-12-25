import { Fragment, useContext } from 'react';
import { Link } from 'react-router-dom';
import { createPortal } from 'react-dom';
import type { ReactNode } from 'react';
import type { PageCrumb } from './context';
import { PageBarSlotContext } from './context';
import { useLocalize } from '~/hooks';

export default function PageBarContent({
  crumbs,
  actions,
  continues = false,
  joined = false,
}: {
  crumbs: PageCrumb[];
  actions?: ReactNode;
  /** The screen's own name sits below the bar, so every crumb is a step on the way and the
   *  path ends in a separator pointing at it. */
  continues?: boolean;
  /** The screen's own header band follows straight under the bar, so the two read as one block
   *  with no rule between them. */
  joined?: boolean;
}) {
  const localize = useLocalize();
  const slot = useContext(PageBarSlotContext);
  if (slot == null) {
    return null;
  }

  return createPortal(
    <>
      <nav
        aria-label={localize('com_ui_breadcrumb')}
        data-page-bar-joined={joined ? '' : undefined}
        className="min-w-0"
      >
        <ol className="m-0 flex min-w-0 list-none items-center gap-1.5 p-0 text-base">
          {crumbs.map((crumb, index) => {
            const isCurrent = !continues && index === crumbs.length - 1;
            return (
              <Fragment key={`${index}-${crumb.label}`}>
                {index > 0 ? (
                  <li aria-hidden="true" className="text-text-tertiary">
                    /
                  </li>
                ) : null}
                <li className="min-w-0 truncate">
                  {crumb.to != null && !isCurrent ? (
                    <Link
                      to={crumb.to}
                      className="text-text-secondary hover:text-text-primary font-normal no-underline"
                    >
                      {crumb.label}
                    </Link>
                  ) : (
                    <span aria-current={isCurrent ? 'page' : undefined} className="font-semibold">
                      {crumb.label}
                    </span>
                  )}
                </li>
              </Fragment>
            );
          })}
          {continues ? (
            <li aria-hidden="true" className="text-text-tertiary">
              /
            </li>
          ) : null}
        </ol>
      </nav>
      {actions != null ? (
        <div className="ms-auto flex shrink-0 items-center gap-2">{actions}</div>
      ) : null}
    </>,
    slot,
  );
}
