import React from 'react';
import '@testing-library/jest-dom';
import { MemoryRouter } from 'react-router-dom';
import { render, screen } from '@testing-library/react';
import PageBarContent from '../PageBarContent';
import PageBar from '../PageBar';

jest.mock('~/hooks', () => ({ useLocalize: () => (key: string) => key }));
jest.mock('~/hooks/Nav/useDrawerViewport', () => () => false);
jest.mock('~/components/Chat/Menus/OpenSidebar', () => () => null);

const renderBar = (content: React.ReactNode) =>
  render(
    <MemoryRouter>
      <PageBar>
        <main>{content}</main>
      </PageBar>
    </MemoryRouter>,
  );

describe('PageBar', () => {
  it('shows the screen name and its actions in the bar above the screen', () => {
    renderBar(
      <PageBarContent
        crumbs={[{ label: 'Projects' }]}
        actions={<button aria-label="New project" />}
      />,
    );

    const bar = screen.getByRole('banner');
    expect(bar).toHaveTextContent('Projects');
    expect(screen.getByText('Projects')).toHaveAttribute('aria-current', 'page');
    expect(bar).toContainElement(screen.getByRole('button', { name: 'New project' }));
  });

  it('links every step before the current screen', () => {
    renderBar(
      <PageBarContent
        crumbs={[
          { label: 'Projects', to: '/projects' },
          { label: 'Science', to: '/projects/1' },
        ]}
      />,
    );

    expect(screen.getByRole('link', { name: 'Projects' })).toHaveAttribute('href', '/projects');
    expect(screen.queryByRole('link', { name: 'Science' })).not.toBeInTheDocument();
    expect(screen.getByText('Science')).toHaveAttribute('aria-current', 'page');
  });

  it('leads up to a screen whose name heads the page below', () => {
    renderBar(<PageBarContent crumbs={[{ label: 'Projects', to: '/projects' }]} continues />);

    expect(screen.getByRole('link', { name: 'Projects' })).toBeInTheDocument();
    expect(screen.getByRole('banner')).toHaveTextContent('Projects/');
  });

  it('marks the bar joined to a header band that follows it', () => {
    const { rerender } = renderBar(<PageBarContent crumbs={[{ label: 'Projects' }]} joined />);
    expect(screen.getByRole('banner').querySelector('[data-page-bar-joined]')).not.toBeNull();

    rerender(
      <MemoryRouter>
        <PageBar>
          <PageBarContent crumbs={[{ label: 'Projects' }]} />
        </PageBar>
      </MemoryRouter>,
    );
    expect(screen.getByRole('banner').querySelector('[data-page-bar-joined]')).toBeNull();
  });

  it('renders nothing outside a page bar', () => {
    render(
      <MemoryRouter>
        <PageBarContent crumbs={[{ label: 'Projects' }]} />
      </MemoryRouter>,
    );
    expect(screen.queryByText('Projects')).not.toBeInTheDocument();
  });
});
