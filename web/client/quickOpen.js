import { writable } from 'svelte/store';

// 命令面板开关，供顶栏入口与全局快捷键共用。
export const quickOpenOpen = writable(false);

export function toggleQuickOpen(open) {
  quickOpenOpen.set(open === undefined ? true : open);
}
