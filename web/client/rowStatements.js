const QUOTE = {
  mysql: (name) => '`' + name.replaceAll('`', '``') + '`',
  mssql: (name) => '[' + name.replaceAll(']', ']]') + ']',
  postgres: (name) => '"' + name.replaceAll('"', '""') + '"',
};

export function quoteIdentifier(engine, name) {
  return (QUOTE[engine] ?? QUOTE.postgres)(String(name));
}

// 字符串统一加引号，避免把带前导零的编号误判为数字。
export function sqlLiteral(engine, value) {
  if (value === null || value === undefined) return 'NULL';
  if (typeof value === 'boolean') return engine === 'mssql' ? (value ? '1' : '0') : value ? 'TRUE' : 'FALSE';
  const text = typeof value === 'object' ? JSON.stringify(value) : String(value);
  const body = text.replaceAll("'", "''");
  if (engine === 'mysql') return "'" + body.replaceAll('\\', '\\\\') + "'";
  return (engine === 'mssql' ? "N'" : "'") + body + "'";
}

// 外键引用：生成指向被引用行的查询草稿，只生成文本，由 DBA 决定是否执行。
export function referenceQuery(engine, schema, table, column, value) {
  return 'SELECT * FROM ' + quoteIdentifier(engine, schema) + '.' + quoteIdentifier(engine, table) +
    ' WHERE ' + quoteIdentifier(engine, column) + ' = ' + sqlLiteral(engine, value) + ';';
}

// columns 与表数据接口一致：[名称, 可写, 主键]。无主键时 UPDATE、DELETE 无法精确定位，返回空串。
export function rowStatement(engine, schema, table, columns, row, action) {
  const target = quoteIdentifier(engine, schema) + '.' + quoteIdentifier(engine, table);
  const writable = columns.filter(([, editable]) => editable);
  const keys = columns.filter(([, , key]) => key);
  const where = keys.map(([name]) => quoteIdentifier(engine, name) + ' = ' + sqlLiteral(engine, row[name])).join(' AND ');
  if (action === 'insert') {
    if (!writable.length) return '';
    const names = writable.map(([name]) => quoteIdentifier(engine, name)).join(', ');
    const values = writable.map(([name]) => sqlLiteral(engine, row[name])).join(', ');
    return `INSERT INTO ${target} (${names}) VALUES (${values});`;
  }
  if (!keys.length) return '';
  if (action === 'delete') return `DELETE FROM ${target} WHERE ${where};`;
  if (action !== 'update') return '';
  const sets = writable
    .filter(([, , key]) => !key)
    .map(([name]) => quoteIdentifier(engine, name) + ' = ' + sqlLiteral(engine, row[name]))
    .join(', ');
  return sets ? `UPDATE ${target} SET ${sets} WHERE ${where};` : '';
}
