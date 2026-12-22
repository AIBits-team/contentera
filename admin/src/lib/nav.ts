/** Navigation helpers (pure). */

export const LOGIN_PATH = '/login';
export const HOME_PATH = '/home';

/**
 * Where to go after signing in. Only same-origin absolute paths are accepted, so a crafted
 * `?next=https://evil.example` or `?next=//evil.example` cannot bounce the user elsewhere.
 */
export function safeNext(next: string | null | undefined, fallback = HOME_PATH): string {
  if (!next || !next.startsWith('/') || next.startsWith('//') || next.startsWith('/\\')) return fallback;
  if (next === LOGIN_PATH || next.startsWith(`${LOGIN_PATH}?`)) return fallback;
  return next;
}

/** `/login?next=…` for a page that needs a session. */
export function loginUrl(path: string, search = ''): string {
  const target = path + search;
  if (target === '/' || target === '' || target === LOGIN_PATH) return LOGIN_PATH;
  return `${LOGIN_PATH}?next=${encodeURIComponent(target)}`;
}

/** Is `href` the current page or a parent of it (for the active nav link)? */
export function isActivePath(href: string, pathname: string): boolean {
  if (href === '/') return pathname === '/';
  return pathname === href || pathname.startsWith(`${href}/`);
}

/** The two halves of the admin: editors work in the User portal, builders and operators in the Developer portal. */
export type Portal = 'user' | 'developer';

export const USER_HOME = '/home';
export const DEVELOPER_HOME = '/developer/overview';

const USER_PREFIXES = ['/website', '/home', '/omni', '/content', '/integrations', '/change-sets', '/agent'];
const DEVELOPER_PREFIXES = ['/developer', '/collections', '/roles', '/users', '/tokens', '/agents', '/kit'];

const under = (prefix: string, path: string) => path === prefix || path.startsWith(`${prefix}/`);

/** Which portal a path belongs to. Paths in neither (the login page) belong to the User portal. */
export function portalForPath(path: string): Portal {
  if (path === '/' || DEVELOPER_PREFIXES.some((p) => under(p, path))) return 'developer';
  if (USER_PREFIXES.some((p) => under(p, path))) return 'user';
  return 'user';
}

export type NavIconName = 'home' | 'spark' | 'doc' | 'send' | 'check' | 'db' | 'plus' | 'bot' | 'shield' | 'user' | 'key' | 'book' | 'calendar' | 'chart' | 'screen' | 'pulse' | 'list';

export interface NavLink {
  href: string;
  label: string;
  icon: NavIconName;
}

export interface NavGroup {
  /** Group heading; empty for the first, unlabelled group. */
  title: string;
  links: NavLink[];
}

/** Links of the User portal after the collection list (which comes from the live schema). */
export const USER_GROUPS: { before: NavGroup[]; after: NavGroup[] } = {
  before: [
    {
      title: '',
      links: [
        { href: USER_HOME, label: 'Home', icon: 'home' },
        { href: '/agent', label: 'Assistant', icon: 'spark' },
        { href: '/change-sets', label: 'Reviews', icon: 'check' }
      ]
    }
  ],
  after: [
    { title: 'Publishing', links: [
      {href:'/omni?view=compose',label:'Compose',icon:'send'},
      {href:'/omni?view=schedule',label:'Schedule',icon:'calendar'},
      {href:'/omni?view=analytics',label:'Analytics',icon:'chart'}
    ] },
    { title: 'Channels', links: [{ href: '/omni', label: 'Omni', icon: 'send' }, { href: '/integrations', label: 'Integrations', icon: 'send' }] },

  ]
};

export const DEVELOPER_GROUPS: NavGroup[] = [
  { title: '', links: [{ href: DEVELOPER_HOME, label: 'Overview', icon: 'doc' }] },
  {
    title: 'Monitoring',
    links: [
      { href: '/developer/health', label: 'Health', icon: 'pulse' },
      { href: '/developer/logs', label: 'Logs', icon: 'list' },
      { href: '/developer/metrics', label: 'Metrics', icon: 'chart' }
    ]
  },
  {
    title: 'Build',
    links: [
      { href: '/', label: 'Data model', icon: 'db' },
      { href: '/collections/new', label: 'New collection', icon: 'plus' }
    ]
  },
  {
    title: 'Agents and MCP',
    links: [
      { href: '/agents', label: 'Agents', icon: 'bot' },
      { href: '/developer/mcp', label: 'MCP servers', icon: 'db' },
      { href: '/developer/evals', label: 'Evals', icon: 'check' }
    ]
  },
  {
    title: 'Access',
    links: [
      { href: '/roles', label: 'Roles & permissions', icon: 'shield' },
      { href: '/users', label: 'Users', icon: 'user' },
      { href: '/developer/secrets', label: 'Secrets', icon: 'key' },
      { href: '/tokens', label: 'API tokens', icon: 'key' }
    ]
  },
  { title: 'Help', links: [{ href: '/kit', label: 'Component kit', icon: 'book' }] }
];
