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
