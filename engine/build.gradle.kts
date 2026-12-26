// SPDX-License-Identifier: Apache-2.0
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins { kotlin("jvm") version "2.4.21" }

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_11
        // Android 11 does not know anything newer than this. The app's own check for Android comes with the app.
        freeCompilerArgs.add("-Xjdk-release=11")
        allWarningsAsErrors = true
    }
}
java { sourceCompatibility = JavaVersion.VERSION_11; targetCompatibility = JavaVersion.VERSION_11 }

dependencies { testImplementation("junit:junit:4.13.2") }

tasks.test {
    maxHeapSize = "1g"
    testLogging { events("passed", "failed"); showStandardStreams = true; exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL }
}

/** Everything that `scripts/test_on_android.sh` needs, in one folder. */
val testJar by tasks.registering(Jar::class) {
    archiveClassifier = "tests"
    from(sourceSets.test.get().output)
}
tasks.register<Sync>("filesForAndroid") {
    from(tasks.jar, testJar, configurations.testRuntimeClasspath)
    into(layout.buildDirectory.dir("android"))
}
