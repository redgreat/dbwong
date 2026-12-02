// 连接侧栏排序，参考 dbx 的 connectionListSort：名称比较使用数字感知的区域排序，
// 收藏优先为默认。属于个人视图偏好，按账号持久化在浏览器本地。
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

export const CONNECTION_SORTS = [
  { value: 'favorite', label: '收藏优先' },
  { value: 'name-asc', label: '名称升序' },
  { value: 'name-desc', label: '名称降序' },
  { value: 'engine', label: '按引擎' },
];

const storageKey = (username) => `dbwong-connection-sort:${username}`;

export function loadConnectionSort(username) {
  if (!username) return 'favorite';
  try {
    const value = localStorage.getItem(storageKey(username));
    return CONNECTION_SORTS.some((item) => item.value === value) ? value : 'favorite';
  } catch {
    return 'favorite';
  }
}

export function saveConnectionSort(username, mode) {
  if (!username) return;
  try {
    localStorage.setItem(storageKey(username), mode);
  } catch {}
}

export function sortConnections(rows, mode, favorites) {
  const favorite = (row) => Number(favorites.includes(row.id));
  const sorted = [...rows];
  switch (mode) {
    case 'name-asc':
      sorted.sort((left, right) => collator.compare(left.name, right.name));
      break;
    case 'name-desc':
      sorted.sort((left, right) => collator.compare(right.name, left.name));
      break;
    case 'engine':
      sorted.sort(
        (left, right) => collator.compare(left.engine, right.engine) || collator.compare(left.name, right.name),
      );
      break;
    default:
      sorted.sort(
        (left, right) => favorite(right) - favorite(left) || collator.compare(left.name, right.name),
      );
  }
  return sorted;
}
