export const CHART_KINDS = [
  { value: 'bar', label: '柱状图' },
  { value: 'line', label: '折线图' },
  { value: 'pie', label: '饼图' },
];

export const CHART_POINT_LIMIT = 500;
const PIE_SLICE_LIMIT = 12;

const NUMERIC_TYPE = /(int|serial|decimal|numeric|float|double|real|money|number)/i;
const isNumeric = (value) => value !== null && value !== undefined && value !== '' && Number.isFinite(Number(value));

// 数值列依据数据类型判定；类型不可识别时，已加载行全部为数字才视为数值列。
export function numericColumns(columns, types, rows) {
  return columns.flatMap((name, index) => {
    if (NUMERIC_TYPE.test(String(types?.[index] ?? ''))) return [index];
    const values = rows.map((row) => row[index]).filter((value) => value !== null && value !== undefined);
    return values.length && values.every(isNumeric) ? [index] : [];
  });
}

export function defaultAxes(columns, numeric) {
  const x = columns.findIndex((_, index) => !numeric.includes(index));
  const y = numeric.find((index) => index !== x);
  return { x: x < 0 ? 0 : x, y: y ?? numeric[0] ?? -1 };
}

// 输出已限量的数据点；空值、非数字的 Y 值跳过。
export function chartPoints(rows, x, y, kind) {
  const points = [];
  let skipped = 0;
  for (const row of rows) {
    if (!isNumeric(row[y])) { skipped += 1; continue; }
    points.push({ label: String(row[x] ?? 'NULL'), value: Number(row[y]) });
  }
  const truncated = points.length > CHART_POINT_LIMIT;
  const limited = points.slice(0, CHART_POINT_LIMIT);
  if (kind === 'pie') return { points: limited.filter((point) => point.value > 0).slice(0, PIE_SLICE_LIMIT), skipped, truncated };
  return { points: limited, skipped, truncated };
}
