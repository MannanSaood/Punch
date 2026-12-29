import { mount } from 'svelte'
import '../shared/theme.css'
import Question from './Question.svelte'

mount(Question, { target: document.getElementById('app')! })
