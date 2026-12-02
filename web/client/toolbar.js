// 顶栏工具项模型，结构参考 dbx 的 toolbarCustomization：左侧主操作、中央弹性区、
// 右侧次常用操作、独立控件区，以及一个可固定到左侧的“更多”菜单。
export const TOOLBAR_ITEM_GROUPS = {
  primary: ['newQuery', 'importExcel', 'exportExcel', 'connections', 'scripts'],
  menu: ['quickOpen', 'history', 'audit', 'releases', 'agent'],
  right: ['theme', 'account'],
  controls: ['settings', 'logout'],
};

export const TOOLBAR_ITEMS = {
  newQuery: { label: '新建查询', icon: '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/><path d="M12 18v-6"/><path d="M9 15h6"/>' },
  importExcel: { label: '导入 Excel', icon: '<path d="M12 3v12"/><path d="m7 10 5 5 5-5"/><path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>' },
  exportExcel: { label: '导出 Excel', icon: '<path d="M12 15V3"/><path d="m7 8 5-5 5 5"/><path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>' },
  connections: { label: '我的连接', icon: '<ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.7 3.6 3 8 3s8-1.3 8-3V5"/><path d="M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3"/>' },
  scripts: { label: '我的脚本', icon: '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/><path d="M16 13H8"/><path d="M16 17H8"/>' },
  history: { label: '查询历史', icon: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 3"/>' },
  quickOpen: { label: '命令面板', icon: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>' },
  audit: { label: '审计日志', icon: '<path d="M8 6h13"/><path d="M8 12h13"/><path d="M8 18h13"/><path d="M3 6h.01"/><path d="M3 12h.01"/><path d="M3 18h.01"/>' },
  releases: { label: '发布审核', icon: '<circle cx="12" cy="12" r="9"/><path d="m9 12 2 2 4-4"/>' },
  agent: { label: 'AI 助手', icon: '<rect x="4" y="8" width="16" height="10" rx="3"/><path d="M12 8V4"/><circle cx="12" cy="4" r="1.6"/><path d="M9 12h.01M15 12h.01"/>' },
  theme: { label: '界面主题', icon: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l2 2m10 10 2 2M5 19l2-2m10-10 2-2"/>' },
  account: { label: '账号', icon: '<circle cx="12" cy="8" r="4"/><path d="M4 21c0-4 3.6-6 8-6s8 2 8 6"/>' },
  settings: { label: '工作台设置', icon: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M5 19l2-2m10-10 2-2"/>' },
  logout: { label: '退出登录', icon: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/>' },
};

export const DEFAULT_TOOLBAR_ORDER = Object.values(TOOLBAR_ITEM_GROUPS).flat();
export const DEFAULT_TOOLBAR_STATE = {
  order: [...DEFAULT_TOOLBAR_ORDER],
  visibility: {},
  pinned: [],
};

const PAGE_KEYS = ['connections', 'scripts', 'audit', 'releases', 'settings', 'agent'];
export const PAGE_LABELS = {
  workbench: '我的工作台',
  connections: '我的连接',
  scripts: '我的脚本',
  audit: '审计日志',
  releases: '发布审核',
  settings: '工作台设置',
  agent: 'AI 助手',
};

function has(value, known) {
  return typeof value === 'string' && known.has(value);
}

export function normalizeOrder(value) {
  const known = new Set(DEFAULT_TOOLBAR_ORDER);
  const saved = Array.isArray(value) ? value.filter((key) => has(key, known)) : [];
  return [...new Set([...saved, ...DEFAULT_TOOLBAR_ORDER])];
}

export function normalizeVisibility(value) {
  const known = new Set(DEFAULT_TOOLBAR_ORDER);
  const result = {};
  if (value && typeof value === 'object') {
    for (const [key, enabled] of Object.entries(value)) {
      if (known.has(key) && typeof enabled === 'boolean') result[key] = enabled;
    }
  }
  return result;
}

export function normalizePinned(value) {
  const menu = new Set(TOOLBAR_ITEM_GROUPS.menu);
  return Array.isArray(value)
    ? [...new Set(value.filter((key) => has(key, menu)))]
    : [];
}

export function normalizeToolbar(value) {
  return {
    order: normalizeOrder(value?.order),
    visibility: normalizeVisibility(value?.visibility),
    pinned: normalizePinned(value?.pinned),
  };
}

export function loadToolbar(username) {
  const fallback = structuredClone(DEFAULT_TOOLBAR_STATE);
  if (!username) return fallback;
  try {
    return normalizeToolbar(JSON.parse(localStorage.getItem(storageKey(username)) ?? 'null'));
  } catch {
    return fallback;
  }
}

export function saveToolbar(username, state) {
  if (!username) return;
  try {
    localStorage.setItem(storageKey(username), JSON.stringify(normalizeToolbar(state)));
  } catch {}
}

export const storageKey = (username) => `dbwong-toolbar:${username}`;

export function isPageKey(key) {
  return PAGE_KEYS.includes(key);
}

export function groupKeys(group) {
  if (group === 'left') return [...TOOLBAR_ITEM_GROUPS.primary, ...TOOLBAR_ITEM_GROUPS.menu];
  return [...TOOLBAR_ITEM_GROUPS[group]];
}

export function orderGroup(order, group) {
  const keys = new Set(groupKeys(group));
  return [...keys].sort((a, b) => order.indexOf(a) - order.indexOf(b));
}

export function visibleItem(key, visibility) {
  return visibility[key] !== false;
}
