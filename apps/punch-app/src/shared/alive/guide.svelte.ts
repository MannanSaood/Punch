// A short guide that is done and not only read: the wall, a code that brings
// two together, both knocking at once, a yes for everything, and pairing. Both
// apps show it, each in its own frame.
import type { How } from './Wall.svelte'

const KEY = 'punch-guide'
export const seen = () => localStorage.getItem(KEY) !== null
export const CODE = '7421-K7M-Q2X'

const STEPS = [
  {
    title: 'There is a wall',
    text: 'Most devices sit behind a router. Others cannot get in, and one side alone cannot change that. Try it.',
    act: 'Push the wall', again: 'Push again',
    after: 'It gives a little, and holds.',
  },
  {
    title: 'A code finds the other side',
    text: 'Send makes a code. The other person types it under Receive.',
    act: 'Type the code', again: 'Type it again',
    after: 'Now the two know about each other. A code works once.',
  },
  {
    title: 'Both knock at once',
    text: 'When both sides knock at the same moment, the wall lets them through.',
    act: 'Knock together', again: 'Knock again',
    after: 'A direct, encrypted way. If a network does not allow one, an encrypted relay helps out, and Punch tells you.',
  },
  {
    title: 'Nothing without your yes',
    text: 'Somebody wants to send you something. It waits outside, and Punch asks you first, every time.',
    act: 'Let it in', again: 'Once more',
    after: 'You see who it is, what it is and how risky it is before you decide.',
  },
  {
    title: 'Pair, and skip the code',
    text: 'For devices that you use often: compare a few words on both, once.',
    act: 'Bring them together', again: 'Once more',
    after: 'They find each other without a code now. You choose what each may do.',
  },
]
const LETTERS = 10

export class Guide {
  at = $state(0)
  /** What this step is about has happened. */
  done = $state(false)
  busy = $state(false)
  push = $state(0)
  letters = $state(0)
  #how = $state<How>('alone')
  #flow = $state<'in' | 'both'>()
  #timers: ReturnType<typeof setTimeout>[] = []

  readonly count = STEPS.length
  readonly step = $derived(STEPS[this.at]!)
  readonly last = $derived(this.at === STEPS.length - 1)
  readonly scene = $derived({
    how: this.#how, flow: this.#flow, push: this.push, open: (this.letters / LETTERS) * 0.6,
    mine: 'clover', theirs: 'gem',
  } as const)
  /** What is typed so far, with dots for the rest. */
  readonly typed = $derived.by(() => {
    let left = this.letters
    return [...CODE].map((it) => (it === '-' ? it : left-- > 0 ? it : '·')).join('')
  })

  constructor() {
    localStorage.setItem(KEY, 'seen')
  }

  #later(time: number, work: () => void) {
    this.#timers.push(setTimeout(work, time))
  }

  act() {
    if (this.busy) return
    const end = () => ([this.busy, this.done] = [false, true])
    this.busy = true
    if (this.at === 0) {
      this.push += 1
      this.#later(450, end)
    } else if (this.at === 1) {
      this.letters = 0
      this.#how = 'alone'
      for (let index = 1; index <= LETTERS; index += 1)
        this.#later(index * 110, () => {
          this.letters = index
          this.push += 1
        })
      this.#later(1500, () => {
        this.#how = 'both'
        end()
      })
    } else if (this.at === 2) {
      this.#flow = undefined
      this.#how = 'knock'
      this.#later(2600, () => {
        this.#how = 'direct'
        this.#flow = 'both'
        end()
      })
    } else if (this.at === 3) {
      this.#how = 'direct'
      this.#flow = 'in'
      this.#later(700, end)
    } else {
      this.#how = 'both'
      this.#later(400, () => (this.#how = 'pair'))
      this.#later(1100, end)
    }
  }

  go(at: number) {
    this.stop()
    this.at = Math.min(Math.max(at, 0), STEPS.length - 1)
    this.busy = this.done = false
    this.letters = 0
    this.#flow = undefined
    this.#how = (['alone', 'alone', 'both', 'offer', 'both'] as const)[this.at]!
  }

  stop() {
    this.#timers.forEach(clearTimeout)
    this.#timers = []
  }
}
