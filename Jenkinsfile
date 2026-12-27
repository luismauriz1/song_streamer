// SPDX-License-Identifier: GPL-3.0-or-later
//
// CI/CD für SongStreamer auf einem Ubuntu-24.04-Agent:
//   Tests → Linux-Build → Windows-Build (Cross-Compiling mit MinGW)
//   → Upload nach Artifactory (nur Branch main).
// Trägt der gebaute Commit das Tag v<Version aus Cargo.toml>, kommt dazu:
//   → Mac-Build auf dem Agent mit dem Label "macos" → GitHub-Release mit allen Dateien.
//
// Benötigte Pakete im Jenkins-Image bzw. auf dem Agent (siehe README, Abschnitt "CI/CD"):
//   apt-get install build-essential pkg-config curl zip nasm mingw-w64 \
//                    clang libclang-dev libfontconfig1-dev libasound2-dev \
//                    libxcb1-dev libxcb-randr0-dev
// Rust richtet die Pipeline beim ersten Lauf selbst ein (rustup im Jenkins-Benutzer).

pipeline {
    agent any

    options {
        buildDiscarder(logRotator(numToKeepStr: '20'))
        disableConcurrentBuilds()
        timeout(time: 90, unit: 'MINUTES')
    }

    parameters {
        booleanParam(name: 'MIT_MAC', defaultValue: false,
                     description: 'Mac-App auch ohne Versions-Tag bauen (nur Artifactory, kein Release)')
    }

    environment {
        // Basis-URL der Artifactory-REST-Schnittstelle und Ziel-Repository (Typ "Generic").
        ART_URL  = 'https://artifacts.luispalle.de/artifactory'
        ART_REPO = 'songstreamer'
        GH_REPO  = 'luismauriz1/song_streamer'
        CARGO_TERM_COLOR = 'never'
    }

    stages {
        stage('Rust einrichten') {
            steps {
                sh '''
                    set -eu
                    export PATH="$HOME/.cargo/bin:$PATH"
                    if ! command -v rustup >/dev/null 2>&1; then
                        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
                            | sh -s -- -y --profile minimal --default-toolchain stable
                    fi
                    rustup update stable --no-self-update
                    rustup target add x86_64-pc-windows-gnu
                    for tool in cc pkg-config zip nasm x86_64-w64-mingw32-gcc clang; do
                        command -v "$tool" >/dev/null 2>&1 \
                            || { echo "Fehlt auf dem Agent: $tool (im Jenkins-Image installieren, siehe Kopf des Jenkinsfile)"; exit 1; }
                    done
                    rustc --version
                    cargo --version
                    rm -rf dist
                '''
                script {
                    env.APP_VERSION = sh(
                        script: "sed -n 's/^version = \"\\(.*\\)\"/\\1/p' Cargo.toml | head -1",
                        returnStdout: true
                    ).trim()
                    env.SHORT_SHA = sh(script: 'git rev-parse --short HEAD', returnStdout: true).trim()
                    // Release = this commit carries the version tag (annotated tags end in ^{}).
                    env.RELEASE = sh(
                        script: '''
                            git ls-remote "https://github.com/$GH_REPO.git" \
                                "refs/tags/v$APP_VERSION" "refs/tags/v$APP_VERSION^{}" \
                                | grep -q "^$(git rev-parse HEAD)" && echo ja || echo nein
                        ''',
                        returnStdout: true
                    ).trim()
                    echo "Release: ${env.RELEASE}"
                    currentBuild.displayName = "#${env.BUILD_NUMBER} ${env.APP_VERSION} (${env.SHORT_SHA})"
                }
            }
        }

        stage('Tests') {
            steps {
                sh '''
                    export PATH="$HOME/.cargo/bin:$PATH"
                    cargo test --workspace --locked
                '''
            }
        }

        stage('Linux bauen') {
            steps {
                sh '''
                    set -eu
                    export PATH="$HOME/.cargo/bin:$PATH"
                    cargo build --release --locked -p songstreamer
                    name="SongStreamer-${APP_VERSION}-linux-x86_64"
                    rm -rf dist/linux && mkdir -p "dist/linux/$name"
                    cp target/release/songstreamer "dist/linux/$name/songstreamer"
                    cp README.md LICENSE "dist/linux/$name/"
                    tar -C dist/linux -czf "dist/$name.tar.gz" "$name"
                '''
            }
        }

        stage('Windows bauen') {
            steps {
                sh '''
                    set -eu
                    export PATH="$HOME/.cargo/bin:$PATH"
                    cargo build --release --locked -p songstreamer --target x86_64-pc-windows-gnu
                    name="SongStreamer-${APP_VERSION}-windows-x86_64"
                    rm -rf dist/windows && mkdir -p "dist/windows/$name"
                    cp target/x86_64-pc-windows-gnu/release/songstreamer.exe "dist/windows/$name/SongStreamer.exe"
                    cp README.md LICENSE "dist/windows/$name/"
                    (cd dist/windows && zip -qr "../$name.zip" "$name")
                '''
            }
        }

        stage('macOS bauen') {
            when {
                branch 'main'
                anyOf {
                    environment name: 'RELEASE', value: 'ja'
                    expression { params.MIT_MAC }
                }
            }
            steps {
                script {
                    // Without the Mac the release still gets the Linux and Windows files; a
                    // later run of the same commit adds the Mac app.
                    try {
                        timeout(time: 40, unit: 'MINUTES') {
                            node('macos') {
                                checkout scm
                                sh '''
                                    set -eu
                                    bash packaging/macos/build_app.sh
                                    mkdir -p dist
                                    rm -f dist/*
                                    cp target/macos/SongStreamer.zip "dist/SongStreamer-$APP_VERSION-macos-$(uname -m).zip"
                                '''
                                stash name: 'macos', includes: 'dist/*.zip'
                            }
                        }
                        unstash 'macos'
                    } catch (err) {
                        unstable("Keine Mac-App in diesem Lauf: ${err}")
                    }
                }
            }
        }

        stage('Nach Artifactory hochladen') {
            when { branch 'main' }
            steps {
                withCredentials([usernamePassword(credentialsId: 'artifactory',
                                                  usernameVariable: 'ART_USER',
                                                  passwordVariable: 'ART_TOKEN')]) {
                    sh '''
                        set -eu
                        target="${ART_URL}/${ART_REPO}/songstreamer/${APP_VERSION}/${BUILD_NUMBER}"
                        props="version=${APP_VERSION};build.number=${BUILD_NUMBER};vcs.revision=${SHORT_SHA}"
                        for f in dist/*.tar.gz dist/*.zip; do
                            file=$(basename "$f")
                            echo "Lade hoch: $file"
                            curl -fsS -u "${ART_USER}:${ART_TOKEN}" \
                                -H "X-Checksum-Sha1: $(sha1sum "$f" | cut -d' ' -f1)" \
                                -H "X-Checksum-Sha256: $(sha256sum "$f" | cut -d' ' -f1)" \
                                -T "$f" "${target}/${file};${props}" >/dev/null
                        done
                        echo "Fertig: ${target}/"
                    '''
                }
            }
        }

        stage('GitHub-Release') {
            when {
                branch 'main'
                environment name: 'RELEASE', value: 'ja'
            }
            steps {
                script {
                    try {
                        withCredentials([string(credentialsId: 'github-release', variable: 'GITHUB_TOKEN')]) {
                            sh '''
                                set -eu
                                git fetch -q --force "https://github.com/$GH_REPO.git" \
                                    "refs/tags/v$APP_VERSION:refs/tags/v$APP_VERSION"
                                sh packaging/jenkins/github_release.sh "$GH_REPO" "v$APP_VERSION" \
                                    dist/*.tar.gz dist/*.zip
                            '''
                        }
                    } catch (err) {
                        unstable("GitHub-Release nicht angelegt (Credential 'github-release' vorhanden?): ${err}")
                    }
                }
            }
        }
    }

    post {
        success {
            archiveArtifacts artifacts: 'dist/*.tar.gz, dist/*.zip', fingerprint: true
        }
    }
}
