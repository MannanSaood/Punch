import { mount } from 'svelte'
import '@xterm/xterm/css/xterm.css'
import './theme.css'
import Terminal from '#terminal'

mount(Terminal, { target: document.getElementById('app')! })
