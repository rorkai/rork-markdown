pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        exclusiveContent {
            forRepository { maven { url = uri(providers.gradleProperty("libraryRepository").get()) } }
            filter { includeGroup("com.rork") }
        }
        google()
        mavenCentral()
    }
    versionCatalogs.create("libs") { from(files("../gradle/libs.versions.toml")) }
}

rootProject.name = "rork-markdown-checks"
include(":views", ":compose")
