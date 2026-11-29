export async function api(path, body) {
    const response = await fetch(path, body === undefined ? {cache:'no-store'} : {
      method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(body)
    });
    if (!response.ok) {
      const error = new Error(({400:'请检查表单内容',401:'请使用有效账号和密码登录',403:'当前账号没有此权限',404:'记录已不存在',409:'名称已存在或记录状态不可用'})[response.status] ?? '服务暂不可用');
      error.status = response.status;
      throw error;
    }
    return response.headers.get('content-type')?.includes('application/json') ? response.json() : null;
  }
