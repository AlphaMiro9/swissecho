pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}
rootProject.name = "SwissEcho"
include(":app")
// Nur zum Erzeugen des Startprofils, siehe CLAUDE.md.
if (providers.gradleProperty("profile").isPresent) include(":profile")
