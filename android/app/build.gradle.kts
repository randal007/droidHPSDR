// droidHPSDR app: Kotlin + Jetpack Compose UI, native core (deskHPSDR + WDSP)
// and the GPU renderer from ../native as one JNI library.
// Needs ../../build-android/arm64-v8a from android/deps/build-deps.sh.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The release key: ~/.config/droidhpsdr-release/release.jks, its password in the file "pass" beside it, or from the environment
// (DROIDHPSDR_KEYSTORE, DROIDHPSDR_KEYSTORE_PASSWORD, DROIDHPSDR_KEY_ALIAS). Never in the repository. Without it a release build
// is signed with the debug key, so anyone can build one.
fun env(name: String): String? = providers.environmentVariable(name).orNull?.takeIf { it.isNotEmpty() }
val releaseKeyDir = File(System.getProperty("user.home"), ".config/droidhpsdr-release")
val releaseKey = env("DROIDHPSDR_KEYSTORE")?.let { File(it) } ?: File(releaseKeyDir, "release.jks").takeIf { it.isFile }

android {
    namespace = "io.github.randal007.droidhpsdr"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    ndkVersion = "27.3.13750724"

    defaultConfig {
        applicationId = "io.github.randal007.droidhpsdr"
        minSdk = 31
        targetSdk = 37
        versionCode = 2
        versionName = "1.0-alpha1"
        // the commit, for bug reports (Report.kt)
        val git = providers.exec { commandLine("git", "rev-parse", "--short=8", "HEAD"); isIgnoreExitValue = true }
            .standardOutput.asText.get().trim().ifEmpty { "?" }
        buildConfigField("String", "GIT", "\"$git\"")
        ndk { abiFilters += "arm64-v8a" }
        externalNativeBuild {
            cmake {
                targets += listOf("droidhpsdr", "droidmap")
                arguments += listOf("-DANDROID_STL=c++_static")   // C++ is only in libdroidmap.so (the world map)
            }
        }
    }
    externalNativeBuild {
        cmake {
            path = file("../native/CMakeLists.txt")
            version = "4.1.2"
        }
    }
    signingConfigs {
        if (releaseKey != null) create("release") {
            val pass = env("DROIDHPSDR_KEYSTORE_PASSWORD") ?: File(releaseKeyDir, "pass").takeIf { it.isFile }?.readText()?.trim()
            storeFile = releaseKey
            storePassword = pass
            keyAlias = env("DROIDHPSDR_KEY_ALIAS") ?: "droidhpsdr"
            keyPassword = pass
            enableV2Signing = true
            enableV3Signing = true   // allows a new key later
        }
    }
    dependenciesInfo { includeInApk = false }   // a list of libraries only Google can read
    buildTypes {
        release {
            isMinifyEnabled = false
            isDebuggable = false
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures { compose = true; buildConfig = true }
    // Winlink's mail part (Pat) is a program, not a library: unpacked on the phone, so that it can be run (native/apps/winlink/wl_mail.c)
    packaging { jniLibs { useLegacyPackaging = true } }
    sourceSets["main"].jniLibs.directories.add("../../build-android/winlink/jni")
}
// Go looks each time whether anything changed (tools/winlink/build.sh)
val winlinkMail = tasks.register<Exec>("winlinkMail") { commandLine("../../tools/winlink/build.sh", "mail-android") }
tasks.named("preBuild") { dependsOn(winlinkMail) }

dependencies {
    val bom = platform("androidx.compose:compose-bom:2026.11.01")
    implementation(bom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.11.1")
    // Remote 2c2: scanning the server's pairing code; Google's scanner (Play services), Randal agreed 2026-12-13
    implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
}

// The Spots engine's tests on the PC, without a test library: ./gradlew spotTest
tasks.register<JavaExec>("spotTest") {
    val unit = tasks.named<Test>("testDebugUnitTest")
    classpath(unit.map { it.testClassesDirs }, unit.map { it.classpath })
    mainClass = "io.github.randal007.droidhpsdr.SpotFeedTestKt"
}
// Who an FT8 message is from (Ft8Text.kt): ./gradlew ft8Test
tasks.register<JavaExec>("ft8Test") {
    val unit = tasks.named<Test>("testDebugUnitTest")
    classpath(unit.map { it.testClassesDirs }, unit.map { it.classpath })
    mainClass = "io.github.randal007.droidhpsdr.Ft8TextTestKt"
}
// The log (Ft8LogText.kt), the world map's sums (MapMath.kt), and PSK Reporter's feed with a made-up server (PskFeed.kt): ./gradlew mapTest pskTest;
// JS8's words (Js8Text.kt): js8Test; WSPR's and WSPRnet: wsprTest; the keyboard modes' contact and macros: textTest; Hell's paper: hellTest; SSTV's words and lines: sstvTest;
// JTTY's words, keys and numbers: jttyTest; what a DSC call says: dscTest; WeFax's stations, times and files: wefaxTest; NAVTEX's messages, repeats and search: navtexTest; the CW reader's stations and words: cwTest; the mode finder's names: finderTest; PureSignal's AmpView from the server: psTest
for ((name, cls) in listOf("themeTest" to "ThemesTestKt", "psTest" to "PsFrameTestKt", "ft8LogTest" to "Ft8LogTestKt", "ft8AutoTest" to "Ft8AutoTestKt", "js8Test" to "Js8TextTestKt", "mapTest" to "MapMathTestKt", "pskTest" to "PskFeedTestKt", "wsprTest" to "WsprTestKt", "textTest" to "TextQsoTestKt", "hellTest" to "HellTextTestKt", "sstvTest" to "SstvTextTestKt", "jttyTest" to "JttyTextTestKt", "dscTest" to "DscTextTest", "wefaxTest" to "WefaxTextTestKt", "navtexTest" to "NavtexTextTestKt", "cwTest" to "CwTextTestKt", "cwKeyTest" to "CwKeyTestKt", "finderTest" to "FinderTextTestKt", "winlinkTest" to "WinlinkTextTestKt", "aprsTest" to "AprsTextTestKt")) tasks.register<JavaExec>(name) {
    val unit = tasks.named<Test>("testDebugUnitTest")
    classpath(unit.map { it.testClassesDirs }, unit.map { it.classpath })
    mainClass = "io.github.randal007.droidhpsdr.$cls"
}
tasks.named("check") { dependsOn("spotTest", "ft8Test", "ft8LogTest", "ft8AutoTest", "js8Test", "mapTest", "pskTest", "wsprTest", "textTest", "hellTest", "sstvTest", "jttyTest", "wefaxTest", "navtexTest", "dscTest", "cwTest", "cwKeyTest", "finderTest", "winlinkTest", "aprsTest", "psTest", "themeTest") }
// The remote engine's PC test runs inside the host test's own network (tools/host-test/remote_test.py),
// so it needs the classpath written down: ./gradlew remoteTestClasspath
tasks.register("remoteTestClasspath") {
    val unit = tasks.named<Test>("testDebugUnitTest")
    dependsOn("compileDebugUnitTestKotlin", "bundleDebugClassesToRuntimeJar")
    val out = layout.buildDirectory.file("remote-test.classpath")
    val cp = unit.map { (it.testClassesDirs + it.classpath).asPath }
    outputs.file(out)
    doLast { out.get().asFile.writeText(cp.get()) }
}
tasks.withType<Test>().configureEach { failOnNoDiscoveredTests = false }   // spotTest runs them
