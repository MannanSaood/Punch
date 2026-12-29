import { mount } from 'svelte'
import '@xterm/xterm/css/xterm.css'
import './theme.css'
import Terminal from './Terminal.svelte'

mount(Terminal, { target: document.getElementById('app')! })
