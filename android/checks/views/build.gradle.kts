plugins {
    alias(libs.plugins.android.application)
}

dependencies {
    implementation("com.rork:rork-markdown:${providers.gradleProperty("libraryVersion").get()}")
}
