<script>
  import Modal from './Modal.svelte';
  import { api } from '../api.js';

  let { onClose } = $props();
  let busy = $state(false);
  let message = $state('');

  function close() {
    if (!busy) onClose();
  }

  async function save(event) {
    event.preventDefault();
    if (busy) return;
    const fields = new FormData(event.currentTarget);
    const currentPassword = fields.get('current_password');
    const newPassword = fields.get('new_password');
    if (newPassword !== fields.get('confirm_password')) {
      message = '两次输入的新密码不一致';
      return;
    }
    busy = true;
    message = '';
    try {
      await api('/api/me/password', { current_password: currentPassword, new_password: newPassword });
      location.reload();
    } catch (error) {
      message = error.status === 403 ? '当前密码错误或账号状态已变更' : error.message;
    } finally {
      busy = false;
    }
  }
</script>

<Modal title="修改密码" {close}>
  <form onsubmit={save} autocomplete="off">
    <p>修改成功后需要使用新密码重新登录。</p>
    <label>当前密码<input name="current_password" type="password" required autocomplete="current-password"></label>
    <label>新密码（12–72 字节）<input name="new_password" type="password" required autocomplete="new-password"></label>
    <label>确认新密码<input name="confirm_password" type="password" required autocomplete="new-password"></label>
    {#if message}<p role="alert">{message}</p>{/if}
    <div class="row-actions">
      <button class="secondary" type="button" disabled={busy} onclick={close}>取消</button>
      <button disabled={busy}>确认</button>
    </div>
  </form>
</Modal>
