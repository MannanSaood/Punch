import { mount } from 'svelte'
import '../shared/theme.css'
import Pointer from './Pointer.svelte'

mount(Pointer, { target: document.getElementById('app')! })
