export const environment = (value) => value === 'production' ? '生产' : '测试';
export const status = (enabled) => enabled ? '启用' : '停用';
export const filterRows = (items, term) => items.filter(row => row.cells.some(cell => String(cell).toLowerCase().includes(term.trim().toLowerCase())));
