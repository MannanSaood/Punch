import { mount } from 'svelte'
import '../../shared/theme.css'
import Tv from './Tv.svelte'

mount(Tv, { target: document.getElementById('app')! })
