plugins {
    id("com.android.application")
}

android {
    namespace = "dev.ameui.starter"
    compileSdk = 36

    defaultConfig {
        applicationId = "dev.ameui.starter"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "1.0"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }
}

val rustManifest = rootProject.file("rust/Cargo.toml")
val rustOutput = layout.projectDirectory.dir("src/main/jniLibs").asFile

tasks.register<Exec>("buildRustAndroid") {
    group = "build"
    description = "Build the Ame NativeActivity library for arm64 and x86_64."
    workingDir = rootProject.projectDir
    commandLine(
        "cargo", "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "-o", rustOutput.absolutePath,
        "build", "--release",
        "--manifest-path", rustManifest.absolutePath,
    )
}

tasks.named("preBuild").configure {
    dependsOn("buildRustAndroid")
}
