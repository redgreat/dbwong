// 外观偏好：强调色与界面密度，按账号记忆（参考 dbx 的配色体系）。
export const ACCENTS = [
  { key: 'blue', label: '蓝' },
  { key: 'green', label: '绿' },
  { key: 'purple', label: '紫' },
  { key: 'orange', label: '橙' },
  { key: 'red', label: '红' },
];

export const DENSITIES = [
  { key: 'standard', label: '标准' },
  { key: 'compact', label: '紧凑' },
];

const KEY = (username) => `dbwong-appearance:${username}`;

export function loadAppearance(username) {
  let saved = null;
  try {
    saved = JSON.parse(localStorage.getItem(KEY(username)) ?? 'null');
  } catch {}
  return {
    accent: ACCENTS.some((item) => item.key === saved?.accent) ? saved.accent : 'blue',
    density: DENSITIES.some((item) => item.key === saved?.density) ? saved.density : 'standard',
  };
}

export function saveAppearance(username, appearance) {
  if (!username) return;
  try {
    localStorage.setItem(KEY(username), JSON.stringify(appearance));
  } catch {}
}

export function applyAppearance(mode, { accent, density }) {
  const root = document.documentElement;
  root.dataset.theme = mode ? 'dark' : 'light';
  root.dataset.accent = accent;
  root.dataset.density = density;
}
