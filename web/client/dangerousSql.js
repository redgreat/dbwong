// 去掉注释与字符串字面量后再判定，避免把字符串里的关键字误判为语句。
function stripNoise(sql) {
  return sql
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .replace(/--[^\n]*/g, ' ')
    .replace(/'(?:[^']|'')*'/g, "''")
    .replace(/"(?:[^"]|"")*"/g, '""');
}

// 返回需要确认的原因列表。DROP、TRUNCATE、DELETE 必须确认；UPDATE 仅在缺少 WHERE 时确认。
export function dangerousReasons(sql) {
  const reasons = [];
  for (const raw of stripNoise(sql).split(/;|^\s*go\s*$/im)) {
    const statement = raw.trim();
    const leading = statement.match(/^[a-z]+/i)?.[0].toUpperCase();
    const verb = leading === 'WITH' ? statement.match(/\b(delete|update|drop|truncate)\b/i)?.[1].toUpperCase() : leading;
    if (!verb) continue;
    if (verb === 'DROP' || verb === 'TRUNCATE' || verb === 'DELETE') {
      reasons.push(`${verb} 语句会删除数据或结构`);
    } else if (verb === 'UPDATE' && !/\bwhere\b/i.test(statement)) {
      reasons.push('UPDATE 缺少 WHERE，将修改整表数据');
    }
  }
  return reasons;
}
