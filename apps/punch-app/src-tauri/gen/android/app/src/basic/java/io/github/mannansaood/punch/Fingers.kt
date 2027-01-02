package io.github.mannansaood.punch

import org.json.JSONObject

/** This version cannot touch the screen. See "Two versions for phones" in the contract. */
object Fingers {
  fun isThere() = false
  fun lift() {}
  fun act(@Suppress("UNUSED_PARAMETER") input: JSONObject) {}
}
