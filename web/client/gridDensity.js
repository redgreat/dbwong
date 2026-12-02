// 结果区与表数据的行距密度、结果列宽。均为个人视图偏好，按账号持久化在浏览器本地。
const densityKey = (username) => `dbwong-grid-density:${username}`;
const widthKey = (username) => `dbwong-grid-widths:${username}`;

export const GRID_DENSITIES = [
  { value: 'standard', label: '标准行距' },
  { value: 'compact', label: '紧凑行距' },
];

export function loadGridDensity(username) {
  if (!username) return 'standard';
  try {
    return localStorage.getItem(densityKey(username)) === 'compact' ? 'compact' : 'standard';
  } catch {
    return 'standard';
  }
}

export function saveGridDensity(username, mode) {
  if (!username) return;
  try {
    localStorage.setItem(densityKey(username), mode === 'compact' ? 'compact' : 'standard');
  } catch {}
}

const freezeKey = (username) => `dbwong-grid-freeze:${username}`;

const hiddenKey = (username) => `dbwong-grid-hidden:${username}`;

const pageSizeKey = (username) => `dbwong-grid-page-size:${username}`;
export const GRID_PAGE_SIZES = [
  { value: 25, label: '25 行/页' },
  { value: 50, label: '50 行/页' },
  { value: 100, label: '100 行/页' },
];

const typeColorKey = (username) => `dbwong-grid-type-colors:${username}`;

const sortKey = (username) => `dbwong-grid-sort:${username}`;

const tableColumnsKey = (username, table) =>
  `dbwong-table-columns:${username}:${table.connection}:${table.schema}.${table.object}`;

const resultFilterKey = (username) => `dbwong-grid-filters:${username}`;

const tabColorKey = (username) => `dbwong-tab-colors:${username}`;
export const TAB_COLORS = [
  { key: 'blue', label: '蓝' },
  { key: 'green', label: '绿' },
  { key: 'orange', label: '橙' },
  { key: 'purple', label: '紫' },
  { key: 'red', label: '红' },
];

export function loadTabColors(username) {
  if (!username) return {};
  try {
    const value = JSON.parse(localStorage.getItem(tabColorKey(username)) ?? '{}');
    return value && typeof value === 'object' ? value : {};
  } catch {
    return {};
  }
}

export function saveTabColors(username, colors) {
  if (!username) return;
  try {
    localStorage.setItem(tabColorKey(username), JSON.stringify(colors));
  } catch {}
}

export function loadResultFilters(username) {
  if (!username) return { search: '', filters: {} };
  try {
    const value = JSON.parse(localStorage.getItem(resultFilterKey(username)) ?? 'null');
    return {
      search: typeof value?.search === 'string' ? value.search : '',
      filters: value?.filters && typeof value.filters === 'object' ? value.filters : {},
    };
  } catch {
    return { search: '', filters: {} };
  }
}

export function saveResultFilters(username, value) {
  if (!username) return;
  try {
    localStorage.setItem(resultFilterKey(username), JSON.stringify(value));
  } catch {}
}

export function loadTableColumns(username, table) {
  if (!username || !table?.connection) return [];
  try {
    const value = JSON.parse(localStorage.getItem(tableColumnsKey(username, table)) ?? '[]');
    return Array.isArray(value) ? [...new Set(value.filter((item) => typeof item === 'string'))] : [];
  } catch {
    return [];
  }
}

export function saveTableColumns(username, table, names) {
  if (!username || !table?.connection) return;
  try {
    localStorage.setItem(tableColumnsKey(username, table), JSON.stringify([...new Set(names)].sort()));
  } catch {}
}

export function loadColumnSort(username) {
  if (!username) return null;
  try {
    const value = JSON.parse(localStorage.getItem(sortKey(username)) ?? 'null');
    return value && typeof value.column === 'string' && typeof value.ascending === 'boolean' ? value : null;
  } catch {
    return null;
  }
}

export function saveColumnSort(username, value) {
  if (!username) return;
  try {
    localStorage.setItem(sortKey(username), JSON.stringify(value));
  } catch {}
}

export function loadTypeColors(username) {
  if (!username) return false;
  try {
    return localStorage.getItem(typeColorKey(username)) === '1';
  } catch {
    return false;
  }
}

export function saveTypeColors(username, value) {
  if (!username) return;
  try {
    localStorage.setItem(typeColorKey(username), value ? '1' : '0');
  } catch {}
}

export function loadPageSize(username) {
  if (!username) return 50;
  try {
    const value = Number(localStorage.getItem(pageSizeKey(username)));
    return [25, 50, 100].includes(value) ? value : 50;
  } catch {
    return 50;
  }
}

export function savePageSize(username, size) {
  if (!username) return;
  try {
    localStorage.setItem(pageSizeKey(username), String(size));
  } catch {}
}

export function loadHiddenColumns(username) {
  if (!username) return [];
  try {
    const value = JSON.parse(localStorage.getItem(hiddenKey(username)) ?? '[]');
    return Array.isArray(value) ? [...new Set(value.filter((item) => typeof item === 'string'))] : [];
  } catch {
    return [];
  }
}

export function saveHiddenColumns(username, names) {
  if (!username) return;
  try {
    localStorage.setItem(hiddenKey(username), JSON.stringify([...new Set(names)].sort()));
  } catch {}
}

export function loadFreezeFirstColumn(username) {
  if (!username) return false;
  try {
    return localStorage.getItem(freezeKey(username)) === '1';
  } catch {
    return false;
  }
}

export function saveFreezeFirstColumn(username, value) {
  if (!username) return;
  try {
    localStorage.setItem(freezeKey(username), value ? '1' : '0');
  } catch {}
}

export function loadColumnWidths(username) {
  if (!username) return {};
  try {
    const value = JSON.parse(localStorage.getItem(widthKey(username)) ?? '{}');
    return value && typeof value === 'object' ? value : {};
  } catch {
    return {};
  }
}

export function saveColumnWidths(username, widths) {
  if (!username) return;
  try {
    localStorage.setItem(widthKey(username), JSON.stringify(widths));
  } catch {}
}
