#!/bin/sh
# ./build.sh [all]: with no argument, `native` stages device/ for a copy to
# /mnt/us; `all` runs `native`, then `desktop`, which builds the desktop app
# carrying that staged Kindle build and installs it as $INSTALLED.
set -eu

TARGET="armv7-unknown-linux-musleabihf"
ROOT="$(cd "$(dirname "$0")" && pwd)"
# $TREE is the Kindle build: what `native` stages and the desktop app carries.
TREE="$ROOT/device/extensions/readinglog"
# $STAMP names the build: a `sha256` line for each file under $TREE but itself
# and dotfiles, in path order. A Kindle's copy says which build it runs.
STAMP="$TREE/build.sha256"
OUT="$TREE/bin/readinglog"
# $BUNDLE is the app `desktop` assembles.
BUNDLE="$ROOT/target/release/bundle/macos/Reading Log.app"
INSTALLED="/Applications/Reading Log.app"

# $VERSION is [workspace.package].version in Cargo.toml.
VERSION="$(awk '/^\[workspace\.package\]/{f=1;next} /^\[/{f=0}
                f && /^version *=/{gsub(/[" ]/,""); sub(/^version=/,""); print; exit}' \
    "$ROOT/Cargo.toml")"
[ -n "$VERSION" ] || { echo "error: no version in [workspace.package]" >&2; exit 1; }

# `sha256` is `sha256sum`, or `shasum -a 256` where there is none: both write
# `<digest>  <path>` and both check such lines with `-c`.
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$@"
    else
        shasum -a 256 "$@"
    fi
}

# `stage SRC DEST NOTE` gives DEST the bytes of SRC, and leaves DEST untouched
# where it holds them already, saying which, with NOTE.
stage() {
    if cmp -s "$1" "$2"; then
        echo "==> unchanged ${2#"$ROOT/"}$3"
    else
        cp "$1" "$2"
        echo "==> staged ${2#"$ROOT/"}$3"
    fi
}

# `native` cross-compiles readinglog-native for $TARGET and stages
# device/extensions/readinglog/ and device/documents/ReadingLog.sh, writing
# nothing under $TREE that it holds already.
native() {
    if ! rustup target list --installed | grep -qx "$TARGET"; then
        echo "error: rustup target '$TARGET' is not installed" >&2
        echo "       fix: rustup target add $TARGET" >&2
        exit 1
    fi

    echo "==> building readinglog $VERSION for $TARGET"
    cargo build --manifest-path "$ROOT/Cargo.toml" --release --target "$TARGET" \
        -p readinglog-native --bin readinglog-native

    # $WORK holds what `native` makes before `stage` puts it under $TREE.
    WORK="$ROOT/target/kindle-stage"
    mkdir -p "$WORK"

    # $OUT drops the `-native` suffix `cargo build` gives the binary.
    BINARY="$ROOT/target/$TARGET/release/readinglog-native"
    mkdir -p "$(dirname "$OUT")"
    stage "$BINARY" "$OUT" " ($(ls -lh "$BINARY" | awk '{print $5}'))"
    chmod +x "$OUT" 2>/dev/null || true
    file "$OUT" 2>/dev/null || true

    # $DUMP is a copy of $ROOT/scripts/dumplogs.sh.
    DUMP="$TREE/bin/dump.sh"
    stage "$ROOT/scripts/dumplogs.sh" "$DUMP" ", from scripts/dumplogs.sh"
    chmod +x "$DUMP" 2>/dev/null || true

    # $CONFIG carries $VERSION in its <version> element.
    CONFIG="$TREE/config.xml"
    sed "s|<version>[^<]*</version>|<version>$VERSION</version>|" "$CONFIG" > "$WORK/config.xml"
    stage "$WORK/config.xml" "$CONFIG" ", at $VERSION"

    # $STAMP after every file it names, and out of its own lines.
    (
        cd "$TREE"
        find . -type f ! -name '.*' ! -name build.sha256 | sed 's|^\./||' | LC_ALL=C sort |
            while IFS= read -r path; do sha256 "$path"; done
    ) > "$WORK/build.sha256"
    stage "$WORK/build.sha256" "$STAMP" ", $(wc -l < "$WORK/build.sha256" | tr -d ' ') files"

    # $TILE carries $COVER on its `# Icon:` line, embedded by device/make-tile.sh.
    TILE="$ROOT/device/documents/ReadingLog.sh"
    COVER="$ROOT/device/assets/cover.png"
    if ! grep -q '^# Icon: data:image/png;base64,' "$TILE" 2>/dev/null; then
        echo "warning: $TILE has no embedded cover — run device/make-tile.sh" >&2
    elif [ -f "$COVER" ] && [ "$COVER" -nt "$TILE" ]; then
        echo "warning: assets/cover.png is newer than the tile's embedded icon" >&2
        echo "         the old cover would ship — run device/make-tile.sh" >&2
    fi

    cat <<'EOF'

==> install — copy these two onto the Kindle

    device/extensions/readinglog/    ->  /mnt/us/extensions/readinglog/
    device/documents/ReadingLog.sh   ->  /mnt/us/documents/ReadingLog.sh

Launch from the library tile or from KUAL; both run bin/readinglog.sh.
The record lives in /mnt/us/extensions/readinglog/sessions.tsv.
Logs, if anything goes wrong, in /mnt/us/logs/readinglog.log.

Diagnostics, for a bug report, write /mnt/us/dumplogs.zip:

    sh /mnt/us/extensions/readinglog/bin/dump.sh

scripts/dumplogs.sh is the same file, for /mnt/us/documents/ where the
jailbreak runs scriptlets.

An open that goes wrong needs the open-path trace, which is off by default
because it is the loudest thing the extension writes. Turn it on, reproduce
the open, turn it off again:

    sh /mnt/us/extensions/readinglog/bin/trace.sh

or the "Reading Log: trace an open" entry in KUAL.

With the desktop app, built by ./build.sh all, a sync puts this build on the
Kindle by itself.
EOF
}

# `desktop` builds readinglog-desktop and assembles $BUNDLE round it: its
# Info.plist, desktop/icons/icon.icns, and $TREE as `native` staged it in
# Contents/Resources/kindle; then puts it at $INSTALLED, any app standing there
# removed first.
desktop() {
    # The app carries $TREE whole: every file $STAMP names, as it names it.
    if ! (cd "$TREE" && sha256 -c build.sha256 >/dev/null); then
        echo "error: device/extensions/readinglog/ is not the build its build.sha256 names" >&2
        echo "       fix: ./build.sh all" >&2
        exit 1
    fi

    echo "==> building Reading Log $VERSION for this Mac"
    cargo build --manifest-path "$ROOT/Cargo.toml" --release \
        -p readinglog-desktop --bin readinglog-desktop

    rm -rf "$BUNDLE"
    mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
    cp "$ROOT/target/release/readinglog-desktop" "$BUNDLE/Contents/MacOS/readinglog-desktop"
    cp "$ROOT/desktop/icons/icon.icns" "$BUNDLE/Contents/Resources/icon.icns"
    ditto "$TREE" "$BUNDLE/Contents/Resources/kindle"
    cat > "$BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>English</string>
	<key>CFBundleDisplayName</key>
	<string>Reading Log</string>
	<key>CFBundleExecutable</key>
	<string>readinglog-desktop</string>
	<key>CFBundleIdentifier</key>
	<string>app.readinglog.desktop</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>Reading Log</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>$VERSION</string>
	<key>CSResourcesFileMapped</key>
	<true/>
	<key>LSMinimumSystemVersion</key>
	<string>10.13</string>
	<key>CFBundleIconFile</key>
	<string>icon.icns</string>
	<key>LSRequiresCarbon</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
</dict>
</plist>
EOF

    rm -rf "$INSTALLED"
    ditto "$BUNDLE" "$INSTALLED"
    echo "==> installed Reading Log $VERSION -> $INSTALLED"
}

case "${1:-}" in
    "") native ;;
    all) native; desktop ;;
    # `desktop` alone would carry whatever device/ held from another build.
    desktop)
        echo "error: the desktop app carries the Kindle build staged with it" >&2
        echo "       fix: ./build.sh all" >&2
        exit 2
        ;;
    *)
        echo "usage: ./build.sh [all]" >&2
        exit 2
        ;;
esac
