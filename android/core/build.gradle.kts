plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}
android {
    namespace = "tech.finux.qoin"
    compileSdk = 36
    defaultConfig { minSdk = 26 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

// libqoin_android.so comes from apps/qoin-android (Rust). build-apks.sh builds it
// into src/main/jniLibs/arm64-v8a before Gradle runs.
val checkNative by tasks.registering {
    doLast {
        val so = file("src/main/jniLibs/arm64-v8a/libqoin_android.so")
        check(so.exists()) { "Missing $so. Run android/build-apks.sh (it builds the Rust library first)." }
    }
}
tasks.named("preBuild") { dependsOn(checkNative) }
