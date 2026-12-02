// 侧栏对象树可见命名空间（模式）筛选，参考 dbx 的 visibleDatabases/visibleSchemas。
// 属于 DBA 个人视图偏好，按连接持久化在浏览器本地，不改变服务端授权。
const storageKey = (connectionId) => `dbwong-visible-schemas:${connectionId}`;

export function loadVisibleNamespaces(connectionId) {
  if (!connectionId) return null;
  try {
    const value = JSON.parse(localStorage.getItem(storageKey(connectionId)) ?? 'null');
    if (!Array.isArray(value)) return null;
    const names = [...new Set(value.filter((item) => typeof item === 'string'))];
    return names.length ? new Set(names) : null;
  } catch {
    return null;
  }
}

export function saveVisibleNamespaces(connectionId, selected) {
  if (!connectionId) return;
  try {
    const value = selected ? [...selected].sort() : null;
    localStorage.setItem(storageKey(connectionId), JSON.stringify(value));
  } catch {}
}
