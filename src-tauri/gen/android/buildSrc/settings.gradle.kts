// Google's mirror of Maven Central before the plugin portal (which sends its downloads to
// Maven Central): Maven Central often refuses CI runners with 429 Too Many Requests.
pluginManagement {
    repositories {
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        gradlePluginPortal()
    }
}
