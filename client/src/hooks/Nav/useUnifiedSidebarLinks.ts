import { useMemo } from 'react';
import { SystemRoles } from 'librechat-data-provider';
import { useLocation, useNavigate } from 'react-router-dom';
import { Folder, MessagesSquare, Users } from 'lucide-react';
import type { NavLink } from '~/common';
import ConversationsSection from '~/components/UnifiedSidebar/ConversationsSection';
import { useAuthContext } from '~/hooks';

export default function useUnifiedSidebarLinks() {
  const navigate = useNavigate();
  const location = useLocation();
  const { user } = useAuthContext();

  return useMemo(() => {
    const links: NavLink[] = [
      {
        title: 'com_ui_chat_history',
        label: '',
        icon: MessagesSquare,
        id: 'conversations',
        Component: ConversationsSection,
      },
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
