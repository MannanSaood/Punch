import { mount } from 'svelte'
import '../shared/theme.css'
import Television from './Television.svelte'

mount(Television, { target: document.getElementById('app')! })
