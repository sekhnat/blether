buildscript {
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2/") // see buildSrc/settings.gradle.kts
        mavenCentral()
    }
    dependencies {
        classpath("com.android.tools.build:gradle:8.11.0")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:1.9.25")
    }
}

allprojects {
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2/") // see buildSrc/settings.gradle.kts
        mavenCentral()
    }
}

tasks.register("clean").configure {
    delete("build")
}

