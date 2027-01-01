pluginManagement {
    repositories {
        google()
        // Resolve the verified Kotlin 2.2.10 compiler directly from Maven Central.
        // The previous WSO2 mirror no longer served the artifact in CI.
        exclusiveContent {
            forRepository {
                maven {
                    name = "kotlinCompilerOfficialCentral"
                    url = uri("https://repo.maven.apache.org/maven2/")
                    metadataSources {
                        mavenPom()
                        ignoreGradleMetadataRedirection()
                    }
                }
            }
            filter {
                includeVersion("org.jetbrains.kotlin", "kotlin-compiler-embeddable", "2.2.10")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        // Apply the same exclusive source to build-tool dependencies.
        exclusiveContent {
            forRepository {
                maven {
                    name = "kotlinCompilerOfficialCentral"
                    url = uri("https://repo.maven.apache.org/maven2/")
                    metadataSources {
                        mavenPom()
                        ignoreGradleMetadataRedirection()
                    }
                }
            }
            filter {
                includeVersion("org.jetbrains.kotlin", "kotlin-compiler-embeddable", "2.2.10")
            }
        }
        mavenCentral()
    }
}

rootProject.name = "RetroMobileWorld"
include(":app")
