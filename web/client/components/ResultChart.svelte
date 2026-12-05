<script>
  import { CHART_KINDS, chartPoints, defaultAxes, numericColumns } from '../resultChart.js';

  let { columns, types = [], rows } = $props();
  const numeric = $derived(numericColumns(columns, types, rows));
  let kind = $state('bar');
  let axes = $state({ x: -1, y: -1 });
  const x = $derived(axes.x >= 0 && axes.x < columns.length ? axes.x : defaultAxes(columns, numeric).x);
  const y = $derived(numeric.includes(axes.y) ? axes.y : defaultAxes(columns, numeric).y);
  const chart = $derived(y >= 0 ? chartPoints(rows, x, y, kind) : { points: [], skipped: 0, truncated: false });
  const total = $derived(chart.points.reduce((sum, point) => sum + point.value, 0));

  const width = 640;
  const height = 300;
  const left = 64;
  const right = 16;
  const top = 16;
  const bottom = 64;
  const plotWidth = width - left - right;
  const plotHeight = height - top - bottom;

  const scale = $derived.by(() => {
    const values = chart.points.map((point) => point.value);
    const low = Math.min(0, ...values);
    let high = Math.max(0, ...values);
    if (high === low) high = low + 1;
    return { low, high };
  });
  const yPosition = (value) => top + ((scale.high - value) / (scale.high - scale.low)) * plotHeight;
  const ticks = $derived(Array.from({ length: 5 }, (_, index) => scale.low + ((scale.high - scale.low) * index) / 4));
  const step = $derived(chart.points.length ? plotWidth / chart.points.length : plotWidth);
  const labelEvery = $derived(Math.max(1, Math.ceil(chart.points.length / 10)));
  const xPosition = (index) => kind === 'line' && chart.points.length > 1
    ? left + (index * plotWidth) / (chart.points.length - 1)
    : left + step * (index + 0.5);
  const color = (index) => `hsl(${(index * 47) % 360} 62% 50%)`;
  const shorten = (text) => (text.length > 12 ? text.slice(0, 11) + '…' : text);
  const baseline = $derived(yPosition(0));

  function slicePath(start, end) {
    const radius = 110;
    const cx = 150;
    const cy = 150;
    const point = (fraction) => {
      const angle = fraction * Math.PI * 2 - Math.PI / 2;
      return [cx + radius * Math.cos(angle), cy + radius * Math.sin(angle)];
    };
    const [x1, y1] = point(start);
    const [x2, y2] = point(end);
    const large = end - start > 0.5 ? 1 : 0;
    return `M ${cx} ${cy} L ${x1} ${y1} A ${radius} ${radius} 0 ${large} 1 ${x2} ${y2} Z`;
  }
  const slices = $derived.by(() => {
    let cursor = 0;
    return chart.points.map((point, index) => {
      const start = cursor;
      cursor += total ? point.value / total : 0;
      return { ...point, index, start, end: cursor, percent: total ? (point.value / total) * 100 : 0 };
    });
  });
</script>

<div class="result-chart" aria-label="结果图表">
  {#if y < 0}
    <p role="status">结果中没有数值列，无法绘制图表。</p>
  {:else}
    <div class="row-actions">
      <label>图表类型<select bind:value={kind}>
        {#each CHART_KINDS as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
      </select></label>
      <label>{kind === 'pie' ? '类别' : 'X 轴'}<select value={x} onchange={(event) => { axes = { x: Number(event.currentTarget.value), y }; }}>
        {#each columns as name, index (index)}<option value={index}>{name || '列 ' + (index + 1)}</option>{/each}
      </select></label>
      <label>{kind === 'pie' ? '数值' : 'Y 轴'}<select value={y} onchange={(event) => { axes = { x, y: Number(event.currentTarget.value) }; }}>
        {#each numeric as index (index)}<option value={index}>{columns[index] || '列 ' + (index + 1)}</option>{/each}
      </select></label>
    </div>
    {#if chart.truncated}<p>仅绘制前 {chart.points.length} 个数据点。</p>{/if}
    {#if chart.skipped}<p>已跳过 {chart.skipped} 行空值或非数字。</p>{/if}
    {#if !chart.points.length}
      <p role="status">没有可绘制的数据。</p>
    {:else if kind === 'pie'}
      <svg viewBox="0 0 {width} {height}" role="img" aria-label="饼图">
        {#if slices.length === 1}
          <circle cx="150" cy="150" r="110" fill={color(0)}></circle>
        {:else}
          {#each slices as slice (slice.index)}
            <path d={slicePath(slice.start, slice.end)} fill={color(slice.index)}><title>{slice.label}: {slice.value} ({slice.percent.toFixed(1)}%)</title></path>
          {/each}
        {/if}
        <g font-size="12">
          {#each slices as slice (slice.index)}
            <rect x="300" y={20 + slice.index * 20} width="10" height="10" fill={color(slice.index)}></rect>
            <text x="318" y={29 + slice.index * 20}>{shorten(slice.label)} · {slice.value} ({slice.percent.toFixed(1)}%)</text>
          {/each}
        </g>
      </svg>
    {:else}
      <svg viewBox="0 0 {width} {height}" role="img" aria-label={kind === 'bar' ? '柱状图' : '折线图'}>
        {#each ticks as tick (tick)}
          <line x1={left} x2={width - right} y1={yPosition(tick)} y2={yPosition(tick)} class="chart-grid"></line>
          <text x={left - 6} y={yPosition(tick) + 4} text-anchor="end" font-size="11">{Number(tick.toFixed(2))}</text>
        {/each}
        <line x1={left} x2={left} y1={top} y2={height - bottom} class="chart-axis"></line>
        <line x1={left} x2={width - right} y1={baseline} y2={baseline} class="chart-axis"></line>
        {#if kind === 'bar'}
          {#each chart.points as point, index (index)}
            <rect x={left + step * index + step * 0.15} y={Math.min(yPosition(point.value), baseline)}
              width={Math.max(1, step * 0.7)} height={Math.max(1, Math.abs(yPosition(point.value) - baseline))} fill={color(0)}>
              <title>{point.label}: {point.value}</title>
            </rect>
          {/each}
        {:else}
          <polyline fill="none" stroke={color(0)} stroke-width="2"
            points={chart.points.map((point, index) => `${xPosition(index)},${yPosition(point.value)}`).join(' ')}></polyline>
          {#each chart.points as point, index (index)}
            <circle cx={xPosition(index)} cy={yPosition(point.value)} r="3" fill={color(0)}><title>{point.label}: {point.value}</title></circle>
          {/each}
        {/if}
        {#each chart.points as point, index (index)}
          {#if index % labelEvery === 0}
            <text x={xPosition(index)} y={height - bottom + 16} text-anchor="end" font-size="11"
              transform="rotate(-30 {xPosition(index)} {height - bottom + 16})">{shorten(point.label)}</text>
          {/if}
        {/each}
      </svg>
    {/if}
  {/if}
</div>
