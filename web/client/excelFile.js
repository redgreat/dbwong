const STATUS_TEXT = {
  400: '请检查表单内容',
  401: '请使用有效账号和密码登录',
  403: '当前账号没有此权限',
  404: '记录已不存在',
  409: '名称已存在或记录状态不可用',
  413: '文件过大',
  422: '数据库拒绝操作或无法建立连接',
  504: '操作超时'
};

function failure(response, detail) {
  const error = new Error(detail || STATUS_TEXT[response.status] || '服务暂不可用');
  error.status = response.status;
  throw error;
}

export async function uploadExcel(path, form) {
  const response = await fetch(path, {method: 'POST', body: form});
  if (!response.ok) {
    let detail = '';
    try {
      const body = await response.json();
      detail = body.message || body.error || '';
    } catch {}
    failure(response, detail);
  }
  return response.headers.get('content-type')?.includes('application/json') ? response.json() : null;
}

export async function downloadExcel(path, body, filename) {
  const response = await fetch(path, {
    method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(body)
  });
  if (!response.ok) {
    let detail = '';
    try {
      const parsed = await response.json();
      detail = parsed.message || parsed.error || '';
    } catch {}
    failure(response, detail);
  }
  const blob = await response.blob();
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return {
    rows: Number(response.headers.get('X-Dbwong-Rows') || 0),
    truncated: response.headers.get('X-Dbwong-Truncated') === '1'
  };
}
