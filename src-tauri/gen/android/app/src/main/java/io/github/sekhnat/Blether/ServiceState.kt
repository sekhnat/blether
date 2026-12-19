package io.github.sekhnat.Blether

/**
 * Whether [ConnectionService] runs, or was asked to start and Android has not started it yet.
 * A service asked to start must reach `startForeground` before it is stopped, or Android ends
 * Blether (`ForegroundServiceDidNotStartInTimeException`): a stop asked while it is starting
 * waits until it is in the foreground ([started]). Called from Rust's threads and the main one.
 */
internal class ServiceState {
  private var running = false
  private var starting = false
  private var stopWhenStarted = false

  /** A start (or a new text) is asked for: true if the service is to be started, false if it
   *  runs (only its notification changes). A stop asked before is forgotten. */
  @Synchronized fun start(): Boolean {
    stopWhenStarted = false
    if (running) return false
    starting = true
    return true
  }

  /** The service is to be started whatever it does now (the phone started, Reconnect). */
  @Synchronized fun starting() {
    stopWhenStarted = false
    starting = true
  }

  /** Android refused to start it. */
  @Synchronized fun startFailed() {
    starting = false
  }

  /** A stop is asked for: true if the service is to be stopped now; false if it is starting,
   *  and stops once in the foreground. */
  @Synchronized fun stop(): Boolean {
    if (starting) {
      stopWhenStarted = true
      return false
    }
    running = false
    return true
  }

  /** The service is in the foreground: true if it is to stop at once (a stop came first). */
  @Synchronized fun started(): Boolean {
    running = true
    starting = false
    val stop = stopWhenStarted
    stopWhenStarted = false
    return stop
  }

  /** The service ended. A start asked since is still waited for. */
  @Synchronized fun destroyed() {
    running = false
  }
}
