import { useMemo } from 'react';
import { Folder, Users } from 'lucide-react';
import { SystemRoles } from 'librechat-data-provider';
import { useLocation, useNavigate } from 'react-router-dom';
import type { NavLink } from '~/common';
import { useAuthContext } from '~/hooks';

export default function useUnifiedSidebarLinks() {
  const navigate = useNavigate();
  const location = useLocation();
  const { user } = useAuthContext();

  return useMemo(() => {
    // Chats live in projects, so there is no chat history panel: the rail leads to the projects.
    const links: NavLink[] = [
      {
        title: 'com_ui_projects',
        label: '',
        icon: Folder,
        id: 'projects',
        onClick: () => {
          if (!location.pathname.startsWith('/projects')) {
            navigate('/projects');
          }
        },
      },
    ];

    if (user?.role === SystemRoles.ADMIN) {
      links.push({
        title: 'com_admin_users_title',
        label: '',
        icon: Users,
        id: 'users',
        onClick: () => {
          if (!location.pathname.startsWith('/users')) {
            navigate('/users');
          }
        },
      });
    }

    return links;
  }, [location.pathname, navigate, user?.role]);
}
