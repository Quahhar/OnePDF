import java.util.Properties

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// Release signing, from a keystore this repository never sees.
//
// `android/key.properties` is gitignored, and so are `*.jks` and `*.keystore`.
// The environment is checked first so a CI runner can supply the same four
// values without writing a file. A build that finds none of it falls back to
// the debug key, which is what keeps `flutter run --release` working on a
// developer's machine — but that build cannot be uploaded to Play, and the
// warning below says so rather than letting it fail at the upload step.
val keyProperties = Properties().apply {
    val file = rootProject.file("key.properties")
    if (file.exists()) file.inputStream().use { load(it) }
}

fun signingValue(property: String, variable: String): String? =
    System.getenv(variable) ?: keyProperties.getProperty(property)

val keystorePath = signingValue("storeFile", "ANDROID_KEYSTORE_PATH")
val keystorePassword = signingValue("storePassword", "ANDROID_KEYSTORE_PASSWORD")
val keystoreAlias = signingValue("keyAlias", "ANDROID_KEY_ALIAS")
val keystoreAliasPassword = signingValue("keyPassword", "ANDROID_KEY_PASSWORD")

val hasReleaseKey =
    keystorePath != null &&
        keystorePassword != null &&
        keystoreAlias != null &&
        keystoreAliasPassword != null &&
        rootProject.file(keystorePath).exists()

android {
    namespace = "com.quahhar.one_pdf_editor"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "com.quahhar.one_pdf_editor"

        // The AdMob application id is the one piece of ad configuration that
        // cannot arrive through --dart-define: Google reads it from the merged
        // manifest before any Dart runs. Taking it from the environment or a
        // -P property keeps it out of version control like every other key,
        // and keeps a release build one command rather than a command plus a
        // remembered file edit.
        //
        // The fallback is Google's public sample id, which serves test ads.
        // Shipping it is harmless but earns nothing, so a release build is
        // expected to pass the real one.
        manifestPlaceholders["admobAppId"] =
            System.getenv("ADMOB_APP_ID")
                ?: (project.findProperty("admobAppId") as String?)
                ?: "ca-app-pub-3940256099942544~3347511713"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        // ML Kit text recognition v2 requires API 23, and the OCR channel is
        // not optional here. Explicit so a future Flutter default cannot
        // silently lower it.
        minSdk = maxOf(flutter.minSdkVersion, 23)
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    signingConfigs {
        if (hasReleaseKey) {
            create("release") {
                storeFile = rootProject.file(keystorePath!!)
                storePassword = keystorePassword
                keyAlias = keystoreAlias
                keyPassword = keystoreAliasPassword
            }
        }
    }

    buildTypes {
        release {
            signingConfig = if (hasReleaseKey) {
                signingConfigs.getByName("release")
            } else {
                logger.warn(
                    "OnePDF: no release keystore found (android/key.properties " +
                        "or ANDROID_KEYSTORE_* in the environment). Signing " +
                        "with the debug key — this build cannot be uploaded " +
                        "to Play.",
                )
                signingConfigs.getByName("debug")
            }
        }
    }
}

dependencies {
    // FileProvider and IntentCompat, for handing a document to another app and
    // taking one back. Present transitively through the Flutter embedding;
    // named here because HostFilesChannel compiles against it directly.
    implementation("androidx.core:core-ktx:1.13.1")

    // Bundled models are available offline on the first scan. A downloaded
    // model can legally return no text before installation completes, which is
    // not an acceptable failure mode for opening a user's document.
    implementation("com.google.mlkit:text-recognition:16.0.1")
    implementation("com.google.mlkit:text-recognition-chinese:16.0.1")
    implementation("com.google.mlkit:text-recognition-devanagari:16.0.1")
    implementation("com.google.mlkit:text-recognition-japanese:16.0.1")
    implementation("com.google.mlkit:text-recognition-korean:16.0.1")
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
