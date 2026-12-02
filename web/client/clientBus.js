import { writable } from 'svelte/store';

// 工作台向顶栏发布当前活动标签的上下文，顶栏据此决定按钮可用状态和中央标题。
export const clientSurface = writable({ connection: '', connectionId: '', canQuery: false, excel: false });
