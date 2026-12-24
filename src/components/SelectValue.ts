import { h } from 'vue'

// A customizable select needs its own label box to ellipsize long values.
// The browser mirrors the selected option into this inert button.
export default function SelectValue() {
  return h('button', { type: 'button' }, [h('selectedcontent', { class: 'truncate' })])
}
