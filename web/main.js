import { mount } from 'svelte';
import App from './App.svelte';
import './shared/styles/base.css';
import './shared/styles/shell.css';
import './shared/styles/resource-list.css';
import './shared/styles/modal.css';
import './admin/admin.css';

mount(App, { target: document.getElementById('app') });
