android {
    namespace = "dev.example.demo"
    defaultConfig {
        applicationId = "com.example.app"
        minSdk = 26
        targetSdk = 36
        versionCode = 7
        versionName = "2.3.1"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }
}
