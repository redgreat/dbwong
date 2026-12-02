// 对象树展开状态，参考 dbx 按连接记忆树展开。属于个人视图偏好，
// 持久化在浏览器本地，只保存命名空间名，不保存对象数据。
const storageKey = (connectionId) => `dbwong-tree-expanded:${connectionId}`;

export function loadExpandedNamespaces(connectionId) {
  if (!connectionId) return [];
  try {
    const value = JSON.parse(localStorage.getItem(storageKey(connectionId)) ?? '[]');
    return Array.isArray(value) ? [...new Set(value.filter((item) => typeof item === 'string'))] : [];
  } catch {
    return [];
  }
}

export function saveExpandedNamespaces(connectionId, schemas) {
  if (!connectionId) return;
  try {
    localStorage.setItem(storageKey(connectionId), JSON.stringify([...new Set(schemas)].sort()));
  } catch {}
}

const groupsKey = (connectionId) => `dbwong-tree-groups:${connectionId}`;

export function loadCollapsedGroups(connectionId) {
  if (!connectionId) return [];
  try {
    const value = JSON.parse(localStorage.getItem(groupsKey(connectionId)) ?? '[]');
    return Array.isArray(value) ? [...new Set(value.filter((item) => typeof item === 'string'))] : [];
  } catch {
    return [];
  }
}

export function saveCollapsedGroups(connectionId, groups) {
  if (!connectionId) return;
  try {
    localStorage.setItem(groupsKey(connectionId), JSON.stringify([...new Set(groups)].sort()));
  } catch {}
}
