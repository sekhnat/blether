package io.github.sekhnat.Blether

/**
 * A message notification's key: its connection and WeeChat's id of its buffer, `<id>@<profile>`,
 * made by Rust (read_notices.rs, `notice_key`). It outlasts Blether's process, unlike the
 * app-wide ids that 0.25.9 and earlier used (a bare number), which name no connection.
 */
internal object NoticeKeys {
  /** The connection a key names; null for one of an earlier version. */
  fun profile(key: String): String? = key.substringAfter('@', "").ifEmpty { null }

  /** Whether a sync of `profile`, after which only `keep` are unread, clears this notification:
   *  one of that connection not kept, or one of an earlier version. */
  fun clearedBySync(key: String, profile: String, keep: Set<String>): Boolean {
    val of = profile(key) ?: return true
    return of == profile && key !in keep
  }
}
