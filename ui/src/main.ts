import { mount } from 'svelte';
import './app.css';
import './themes/fonts.css';
import './themes/cyber.css';
import './themes/river.css';
import './themes/constellation.css';
import './themes/console.css';
import './themes/threads.css';
import './themes/riso.css';
import './themes/abyss.css';
import './themes/concrete.css';
import './themes/ember.css';
import App from './App.svelte';

export default mount(App, { target: document.getElementById('app')! });
